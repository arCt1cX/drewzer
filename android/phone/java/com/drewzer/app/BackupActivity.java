package com.drewzer.app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;

import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/**
 * Attività trasparente per il backup: mostra il selettore di file di Android (memoria del
 * telefono, Drive…) e copia il file da/verso la cartella dell'app. Serve perché NativeActivity
 * non riceve i risultati. Nessun permesso di archiviazione necessario.
 */
public class BackupActivity extends Activity {
    static final String SAVE = "save", FILE = "file";
    private static final int CMD_SAVED = 10, CMD_PICKED = 11;
    private static final long MAX = 64L << 20;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (state != null) return; // ricreata mentre il selettore è aperto: il risultato arriva lo stesso
        boolean save = getIntent().getBooleanExtra(SAVE, true);
        Intent i = new Intent(save ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT);
        i.addCategory(Intent.CATEGORY_OPENABLE);
        if (save) {
            i.setType("application/json");
            i.putExtra(Intent.EXTRA_TITLE, "Drewzer-backup-" + new SimpleDateFormat("yyyy-MM-dd", Locale.US).format(new Date()) + ".json");
        } else {
            // un .json arrivato da WhatsApp può avere un tipo qualsiasi: si controlla dopo
            i.setType("*/*");
        }
        try {
            startActivityForResult(i, 1);
        } catch (RuntimeException e) {
            Log.w("drewzer", "selettore file: " + e);
            if (save) PlaybackService.send(CMD_SAVED, 0);
            finish();
        }
    }

    @Override
    protected void onActivityResult(int req, int result, Intent data) {
        final Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
        finish();
        if (uri == null) return; // annullato
        final boolean save = getIntent().getBooleanExtra(SAVE, true);
        final String file = getIntent().getStringExtra(FILE);
        final android.content.ContentResolver cr = getApplicationContext().getContentResolver();
        new Thread(new Runnable() {
            public void run() {
                boolean ok = false;
                try (InputStream in = save ? new FileInputStream(file) : cr.openInputStream(uri);
                     OutputStream out = save ? cr.openOutputStream(uri, "wt") : new FileOutputStream(file)) {
                    byte[] b = new byte[65536];
                    long tot = 0;
                    for (int n; (n = in.read(b)) > 0 && tot <= MAX; tot += n) out.write(b, 0, n);
                    ok = tot <= MAX;
                } catch (Exception e) {
                    Log.w("drewzer", "backup: " + e);
                }
                // file scelto illeggibile: Rust se ne accorge leggendolo e avvisa
                PlaybackService.send(save ? CMD_SAVED : CMD_PICKED, ok ? 1 : 0);
            }
        }, "drewzer-backup").start();
    }
}
