package com.drewzer.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.util.Log;
import android.view.KeyEvent;

import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;

/**
 * Riproduzione in background per Drewzer sul telefono.
 *
 * L'audio lo fa il motore Rust; questo servizio in primo piano tiene vivo il processo a
 * schermo spento e mostra i comandi (notifica, schermata di blocco, cuffie Bluetooth).
 * Rust chiama {@link #update} a ogni cambio di brano o di stato; i tasti tornano a Rust
 * con {@link #nativeCommand} (registrato da Rust con RegisterNatives).
 */
public class PlaybackService extends Service {
    public static final int CMD_PLAY = 1, CMD_PAUSE = 2, CMD_NEXT = 3, CMD_PREV = 4, CMD_SEEK = 5, CMD_TOGGLE = 6;

    private static final String CHANNEL = "playback";
    private static final int NOTIF_ID = 1;
    private static final String ACTION = "com.drewzer.app.CMD";

    static native void nativeCommand(int cmd, long arg);

    private static PlaybackService instance;
    private static final Handler main = new Handler(Looper.getMainLooper());

    // ultimo stato ricevuto da Rust (il servizio può nascere dopo)
    private static String sTitle = "", sArtist = "", sAlbum = "", sCover = "";
    private static boolean sPlaying;
    /** In riproduzione ma senza dati (rete lenta): il tempo della notifica deve stare fermo. */
    private static boolean sBuffering;
    private static long sPos, sDur;
    /** Quando è stata misurata sPos (elapsedRealtime): l'auto calcola da qui la posizione. */
    private static long sPosAt;
    private static Bitmap sArt;
    private static String sArtFor = "";

    // focus audio: chiamate, sveglie, altre app musicali mettono in pausa Drewzer
    private static AudioManager audio;
    private static AudioFocusRequest focusReq;
    private static boolean hasFocus;
    /** In pausa per una chiamata / un avviso: riprende quando il focus torna. */
    private static boolean resumeOnGain;
    private static final AudioManager.OnAudioFocusChangeListener focusListener = new AudioManager.OnAudioFocusChangeListener() {
        public void onAudioFocusChange(int change) {
            switch (change) {
                case AudioManager.AUDIOFOCUS_GAIN:
                    hasFocus = true;
                    if (resumeOnGain) {
                        resumeOnGain = false;
                        send(CMD_PLAY, 0);
                    }
                    break;
                case AudioManager.AUDIOFOCUS_LOSS:
                    // un'altra app musicale: pausa e basta
                    hasFocus = false;
                    resumeOnGain = false;
                    if (sPlaying) send(CMD_PAUSE, 0);
                    break;
                case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                    // chiamata (anche WhatsApp), sveglia, assistente: pausa, poi riprende
                    hasFocus = false;
                    if (sPlaying) {
                        resumeOnGain = true;
                        send(CMD_PAUSE, 0);
                    }
                    break;
                case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK:
                    // navigatore, notifiche: il volume lo abbassa il sistema da solo
                    break;
            }
        }
    };

    private static void requestFocus(Context ctx) {
        if (hasFocus) return;
        if (audio == null) audio = (AudioManager) ctx.getApplicationContext().getSystemService(Context.AUDIO_SERVICE);
        int r;
        if (Build.VERSION.SDK_INT >= 26) {
            if (focusReq == null) {
                focusReq = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                        .setAudioAttributes(new AudioAttributes.Builder()
                                .setUsage(AudioAttributes.USAGE_MEDIA)
                                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                                .build())
                        .setOnAudioFocusChangeListener(focusListener, main)
                        .build();
            }
            r = audio.requestAudioFocus(focusReq);
        } else {
            r = audio.requestAudioFocus(focusListener, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN);
        }
        hasFocus = r == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
    }

    private static void abandonFocus() {
        resumeOnGain = false;
        if (!hasFocus || audio == null) return;
        if (Build.VERSION.SDK_INT >= 26 && focusReq != null) audio.abandonAudioFocusRequest(focusReq);
        else audio.abandonAudioFocus(focusListener);
        hasFocus = false;
    }

    // cuffie staccate / Bluetooth scollegato: pausa invece di suonare dall'altoparlante
    private final BroadcastReceiver noisy = new BroadcastReceiver() {
        @Override public void onReceive(Context c, Intent i) {
            if (AudioManager.ACTION_AUDIO_BECOMING_NOISY.equals(i.getAction()) && sPlaying) {
                resumeOnGain = false;
                send(CMD_PAUSE, 0);
            }
        }
    };

    private MediaSession session;
    private PowerManager.WakeLock wake;
    private boolean foreground;

    /** Da Rust (qualsiasi thread): stato del brano in riproduzione. */
    public static void update(final Context ctx, final String title, final String artist, final String album,
                              final String cover, final boolean playing, final boolean buffering,
                              final long posMs, final long durMs) {
        main.post(new Runnable() {
            public void run() {
                // l'utente ha ripreso a mano: niente ripresa automatica a fine chiamata
                if (playing && !sPlaying) {
                    resumeOnGain = false;
                    requestFocus(ctx);
                }
                sTitle = title; sArtist = artist; sAlbum = album; sPlaying = playing; sBuffering = buffering; sPos = posMs; sDur = durMs;
                sPosAt = SystemClock.elapsedRealtime();
                if (!cover.equals(sCover)) {
                    sCover = cover;
                    loadArt(cover);
                }
                if (instance != null) {
                    instance.refresh();
                } else if (playing) {
                    Intent i = new Intent(ctx, PlaybackService.class);
                    try {
                        if (Build.VERSION.SDK_INT >= 26) ctx.startForegroundService(i); else ctx.startService(i);
                    } catch (RuntimeException e) {
                        // Android 12+: vietato avviarlo dallo sfondo. Un'eccezione qui chiuderebbe l'app
                        Log.w("drewzer", "servizio non avviato: " + e);
                    }
                }
            }
        });
    }

    /** Da Rust: salva / scegli il file di backup (vedi BackupActivity). */
    public static void backup(final Context ctx, final boolean save, final String file) {
        main.post(new Runnable() {
            public void run() {
                ctx.startActivity(new Intent(ctx, BackupActivity.class)
                        .putExtra(BackupActivity.SAVE, save).putExtra(BackupActivity.FILE, file));
            }
        });
    }

    /** Da Rust: niente più da riprodurre, togli la notifica. */
    public static void stop() {
        main.post(new Runnable() {
            public void run() {
                abandonFocus();
                if (instance != null) instance.stopSelf();
            }
        });
    }

    private static void loadArt(final String url) {
        if (url == null || url.isEmpty()) { sArt = null; return; }
        new Thread(new Runnable() {
            public void run() {
                Bitmap b = null;
                try {
                    HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
                    c.setConnectTimeout(8000);
                    c.setReadTimeout(8000);
                    InputStream in = c.getInputStream();
                    b = BitmapFactory.decodeStream(in);
                    in.close();
                } catch (Exception e) {
                    b = null;
                }
                final Bitmap fb = b;
                main.post(new Runnable() {
                    public void run() {
                        if (!url.equals(sCover)) return;
                        sArt = fb;
                        sArtFor = url;
                        if (instance != null) instance.refresh();
                    }
                });
            }
        }, "drewzer-art").start();
    }

    @Override
    public void onCreate() {
        super.onCreate();
        instance = this;
        NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(CHANNEL) == null) {
            NotificationChannel ch = new NotificationChannel(CHANNEL, "Riproduzione", NotificationManager.IMPORTANCE_LOW);
            ch.setShowBadge(false);
            nm.createNotificationChannel(ch);
        }
        session = new MediaSession(this, "Drewzer");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { send(CMD_PLAY, 0); }
            @Override public void onPause() { send(CMD_PAUSE, 0); }
            @Override public void onSkipToNext() { send(CMD_NEXT, 0); }
            @Override public void onSkipToPrevious() { send(CMD_PREV, 0); }
            @Override public void onSeekTo(long pos) { send(CMD_SEEK, pos); }
            @Override public void onStop() { send(CMD_PAUSE, 0); }
            @Override public boolean onMediaButtonEvent(Intent intent) {
                KeyEvent ke = intent == null ? null : (KeyEvent) intent.getParcelableExtra(Intent.EXTRA_KEY_EVENT);
                if (ke == null) return super.onMediaButtonEvent(intent);
                return mediaKey(ke) || super.onMediaButtonEvent(intent);
            }
        });
        Intent launch = getPackageManager().getLaunchIntentForPackage(getPackageName());
        if (launch != null) {
            session.setSessionActivity(PendingIntent.getActivity(this, 0, launch, PendingIntent.FLAG_IMMUTABLE));
        }
        session.setActive(true);
        PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
        wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "drewzer:playback");
        wake.setReferenceCounted(false);
        registerReceiver(noisy, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
    }

    // tasti media (auto via Bluetooth/USB, cuffie)
    private static final long TOGGLE_WINDOW_MS = 500, REPEAT_MS = 700;
    private int lastKey;
    private long lastKeyAt;
    private boolean togglePending;
    private final Runnable toggleNow = new Runnable() {
        public void run() {
            togglePending = false;
            send(CMD_TOGGLE, 0);
        }
    };

    /**
     * Tasti media gestiti qui invece che da MediaSession.Callback di sistema: quello considera
     * DUE play/pausa ravvicinati come "brano successivo" (doppio tocco delle cuffie). Molte
     * autoradio mandano play/pausa due volte di fila (al collegamento, toccando il loro schermo)
     * e la canzone cambiava da sola. Qui un doppio play/pausa non fa nulla, uno solo mette in
     * pausa / riprende; play, pausa, avanti e indietro ripetuti subito (stesso tasto inviato due
     * volte) contano una volta sola.
     */
    private boolean mediaKey(KeyEvent ke) {
        int code = ke.getKeyCode();
        switch (code) {
            case KeyEvent.KEYCODE_MEDIA_PLAY: case KeyEvent.KEYCODE_MEDIA_PAUSE: case KeyEvent.KEYCODE_MEDIA_STOP:
            case KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE: case KeyEvent.KEYCODE_HEADSETHOOK:
            case KeyEvent.KEYCODE_MEDIA_NEXT: case KeyEvent.KEYCODE_MEDIA_PREVIOUS:
                break;
            default:
                return false;
        }
        // solo la pressione (non il rilascio né la ripetizione del tasto tenuto premuto)
        if (ke.getAction() != KeyEvent.ACTION_DOWN || ke.getRepeatCount() > 0) return true;
        long now = SystemClock.uptimeMillis();
        if (code == KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE || code == KeyEvent.KEYCODE_HEADSETHOOK) {
            if (togglePending) {
                // secondo play/pausa entro la finestra: si annullano, niente salto di brano
                main.removeCallbacks(toggleNow);
                togglePending = false;
            } else {
                togglePending = true;
                main.postDelayed(toggleNow, TOGGLE_WINDOW_MS);
            }
            return true;
        }
        boolean dup = code == lastKey && now - lastKeyAt < REPEAT_MS;
        lastKey = code;
        lastKeyAt = now;
        if (dup) return true;
        switch (code) {
            case KeyEvent.KEYCODE_MEDIA_PLAY: send(CMD_PLAY, 0); break;
            case KeyEvent.KEYCODE_MEDIA_PAUSE: case KeyEvent.KEYCODE_MEDIA_STOP: send(CMD_PAUSE, 0); break;
            case KeyEvent.KEYCODE_MEDIA_NEXT: send(CMD_NEXT, 0); break;
            case KeyEvent.KEYCODE_MEDIA_PREVIOUS: send(CMD_PREV, 0); break;
        }
        return true;
    }

    static void send(int cmd, long arg) {
        try {
            nativeCommand(cmd, arg);
        } catch (Throwable t) {
            // libreria non ancora pronta
        }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION.equals(intent.getAction())) {
            send(intent.getIntExtra("cmd", 0), 0);
        }
        refresh();
        return START_NOT_STICKY;
    }

    private PendingIntent action(int cmd) {
        Intent i = new Intent(this, PlaybackService.class).setAction(ACTION).putExtra("cmd", cmd);
        return PendingIntent.getService(this, cmd, i, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    void refresh() {
        MediaMetadata.Builder md = new MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, sTitle)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, sArtist)
                .putString(MediaMetadata.METADATA_KEY_ALBUM, sAlbum)
                .putLong(MediaMetadata.METADATA_KEY_DURATION, sDur);
        if (sArt != null && sCover.equals(sArtFor)) md.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, sArt);
        session.setMetadata(md.build());
        int state = !sPlaying ? PlaybackState.STATE_PAUSED : sBuffering ? PlaybackState.STATE_BUFFERING : PlaybackState.STATE_PLAYING;
        session.setPlaybackState(new PlaybackState.Builder()
                .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE
                        | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_SEEK_TO)
                .setState(state, sPos, state == PlaybackState.STATE_PLAYING ? 1f : 0f, sPosAt)
                .build());

        Notification.Builder nb = Build.VERSION.SDK_INT >= 26 ? new Notification.Builder(this, CHANNEL) : new Notification.Builder(this);
        int icon = getResources().getIdentifier("ic_notif", "drawable", getPackageName());
        nb.setSmallIcon(icon != 0 ? icon : getApplicationInfo().icon)
                .setContentTitle(sTitle)
                .setContentText(sArtist)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setOngoing(sPlaying)
                .setShowWhen(false)
                .setContentIntent(session.getController().getSessionActivity())
                .addAction(new Notification.Action.Builder(android.R.drawable.ic_media_previous, "Precedente", action(CMD_PREV)).build())
                .addAction(sPlaying
                        ? new Notification.Action.Builder(android.R.drawable.ic_media_pause, "Pausa", action(CMD_PAUSE)).build()
                        : new Notification.Action.Builder(android.R.drawable.ic_media_play, "Riproduci", action(CMD_PLAY)).build())
                .addAction(new Notification.Action.Builder(android.R.drawable.ic_media_next, "Successivo", action(CMD_NEXT)).build())
                .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()).setShowActionsInCompactView(0, 1, 2));
        if (sArt != null && sCover.equals(sArtFor)) nb.setLargeIcon(sArt);
        Notification n = nb.build();

        // Anche IN PAUSA il servizio resta in primo piano per un po'. Se ne uscisse subito, l'app
        // diventerebbe un processo qualunque in sottofondo: aprendo un'app pesante che ferma la
        // musica (Instagram, TikTok) Android la chiudeva per fare spazio, e si perdeva tutto.
        main.removeCallbacks(release);
        if (sPlaying || foreground) {
            goForeground(n);
        } else {
            ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).notify(NOTIF_ID, n);
        }
        if (sPlaying) {
            if (!wake.isHeld()) wake.acquire();
        } else {
            if (foreground) main.postDelayed(release, KEEP_PAUSED_MS);
            if (wake.isHeld()) wake.release();
        }
    }

    /** Quanto resta "in primo piano" con la musica in pausa. */
    private static final long KEEP_PAUSED_MS = 60 * 60 * 1000;

    /** In pausa da tanto: la notifica resta (si può riprendere) ma il sistema può chiudere l'app. */
    private final Runnable release = new Runnable() {
        public void run() {
            if (sPlaying || !foreground) return;
            stopForeground(false);
            foreground = false;
        }
    };

    private void goForeground(Notification n) {
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(NOTIF_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            } else {
                startForeground(NOTIF_ID, n);
            }
            foreground = true;
        } catch (RuntimeException e) {
            // Android 12+ può vietarlo dallo sfondo (ForegroundServiceStartNotAllowedException):
            // meglio solo la notifica che l'app chiusa
            Log.w("drewzer", "primo piano negato: " + e);
            ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).notify(NOTIF_ID, n);
        }
    }

    @Override
    public void onTaskRemoved(Intent rootIntent) {
        // app tolta dalle recenti: la musica si ferma con lei
        stopSelf();
    }

    @Override
    public void onDestroy() {
        instance = null;
        try { unregisterReceiver(noisy); } catch (Exception e) { }
        abandonFocus();
        main.removeCallbacks(release);
        if (wake != null && wake.isHeld()) wake.release();
        if (session != null) {
            session.setActive(false);
            session.release();
        }
        ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).cancel(NOTIF_ID);
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
