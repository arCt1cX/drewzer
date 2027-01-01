//! Telefono Android: servizio di riproduzione in primo piano (android/phone/java).
//!
//! Tiene vivo il processo a schermo spento e mostra i comandi nella notifica, sulla schermata
//! di blocco e alle cuffie Bluetooth. Lo stato arriva da `app.rs` (`update`), i tasti tornano
//! con `nativeCommand` → `app::media_command`.

use jni::objects::{GlobalRef, JClass, JObject, JValue};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, JavaVM, NativeMethod};
use std::sync::OnceLock;

const CLASS: &str = "com.drewzer.app.PlaybackService";

struct Java {
    vm: JavaVM,
    activity: GlobalRef,
    class: GlobalRef,
}

static JAVA: OnceLock<Option<Java>> = OnceLock::new();

fn java() -> Option<&'static Java> {
    JAVA.get_or_init(|| match init() {
        Ok(j) => Some(j),
        Err(e) => {
            log::warn!("servizio di riproduzione non disponibile: {e}");
            None
        }
    })
    .as_ref()
}

fn init() -> jni::errors::Result<Java> {
    let app = crate::ANDROID_APP.get().ok_or(jni::errors::Error::NullPtr("app"))?;
    // SAFETY: puntatori di NativeActivity, validi per tutta la vita del processo.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM)? };
    let mut env = vm.attach_current_thread_permanently()?;
    let act = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
    // le classi dell'APK le vede solo il class loader dell'app, non quello di sistema
    let loader = env.call_method(&act, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let name = env.new_string(CLASS)?;
    let cls = env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?.l()?;
    let cls = JClass::from(cls);
    env.register_native_methods(
        &cls,
        &[NativeMethod { name: "nativeCommand".into(), sig: "(IJ)V".into(), fn_ptr: native_command as *mut std::ffi::c_void }],
    )?;
    let class = env.new_global_ref(&cls)?;
    let activity = env.new_global_ref(&act)?;
    Ok(Java { vm, activity, class })
}

extern "system" fn native_command(_env: JNIEnv, _cls: JClass, cmd: jint, arg: jlong) {
    crate::app::media_command(cmd, arg);
}

/// Brano in riproduzione (o in pausa): aggiorna notifica e sessione multimediale.
pub fn update(title: &str, artist: &str, album: &str, cover: &str, playing: bool, buffering: bool, pos_ms: i64, dur_ms: i64) {
    let Some(j) = java() else { return };
    let r = (|| -> jni::errors::Result<()> {
        let mut env = j.vm.attach_current_thread_permanently()?;
        let cls: &JClass = j.class.as_obj().into();
        let (t, a, al, c) = (env.new_string(title)?, env.new_string(artist)?, env.new_string(album)?, env.new_string(cover)?);
        env.call_static_method(
            cls,
            "update",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZZJJ)V",
            &[
                JValue::Object(j.activity.as_obj()),
                JValue::Object(&t),
                JValue::Object(&a),
                JValue::Object(&al),
                JValue::Object(&c),
                JValue::Bool(playing as u8),
                JValue::Bool(buffering as u8),
                JValue::Long(pos_ms),
                JValue::Long(dur_ms),
            ],
        )?;
        Ok(())
    })();
    if let Err(e) = r {
        log::warn!("notifica: {e}");
        clear_exception();
    }
}

/// Niente più musica: via la notifica.
pub fn stop() {
    let Some(j) = java() else { return };
    let r = (|| -> jni::errors::Result<()> {
        let mut env = j.vm.attach_current_thread_permanently()?;
        let cls: &JClass = j.class.as_obj().into();
        env.call_static_method(cls, "stop", "()V", &[])?;
        Ok(())
    })();
    if r.is_err() {
        clear_exception();
    }
}

/// Backup: apre il selettore di file di Android per salvare `file` (`save`) o per sceglierne
/// uno da copiarci dentro. L'esito torna con `nativeCommand` (10 = salvato, 11 = da leggere).
pub fn backup(save: bool, file: &std::path::Path) {
    let Some(j) = java() else { return };
    let r = (|| -> jni::errors::Result<()> {
        let mut env = j.vm.attach_current_thread_permanently()?;
        let cls: &JClass = j.class.as_obj().into();
        let f = env.new_string(file.to_string_lossy())?;
        env.call_static_method(
            cls,
            "backup",
            "(Landroid/content/Context;ZLjava/lang/String;)V",
            &[JValue::Object(j.activity.as_obj()), JValue::Bool(save as u8), JValue::Object(&f)],
        )?;
        Ok(())
    })();
    if let Err(e) = r {
        log::warn!("backup: {e}");
        clear_exception();
    }
}

fn clear_exception() {
    if let Some(j) = JAVA.get().and_then(|j| j.as_ref()) {
        if let Ok(mut env) = j.vm.attach_current_thread_permanently() {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_describe();
                let _ = env.exception_clear();
            }
        }
    }
}
