package dev.itsthazg.studlume;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageInfo;
import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.io.File;
import java.io.FileWriter;
import java.io.IOException;
import java.io.PrintWriter;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;

/**
 * Auto-forwarding entry screen with crash diagnostics.
 *
 * <p>On launch it records the attempt, then starts the game activity
 * immediately (no button). If the native side keeps dying before reaching
 * gameplay, after two attempts this screen stops forwarding and shows the
 * recorded logs instead, so the failure stays visible and readable. The
 * native side appends its startup/panic log to {@code rust-crash.log} in
 * the app-specific external files directory, and writes
 * {@code rust-alive.log} once gameplay starts, which resets the counter.
 */
public class LauncherActivity extends Activity {
    private static final String PREFS = "launch_attempts";
    private static final String KEY_ATTEMPTS = "attempts";
    private static final String KEY_LAST_ATTEMPT = "last_attempt_ms";
    private static final String KEY_LAST_VERSION = "last_version_code";
    private static final int MAX_ATTEMPTS = 2;
    /** Largest slice of each log file shown on screen (the end of the file). */
    private static final int MAX_LOG_BYTES = 24 * 1024;
    /** Log files above this size are discarded when the app is launched. */
    private static final long MAX_LOG_FILE_BYTES = 256 * 1024;
    private static boolean crashHandlerInstalled;

    private TextView status;
    private Button retry;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        buildUi();
        installCrashHandler();
        rotateIfLarge("rust-crash.log");
        rotateIfLarge("java-crash.log");
        // The first line of every attempt names the installed build, so a log
        // from an older APK can never be mistaken for the current one.
        appendLog(this, "rust-crash.log", "LAUNCHER " + versionLabel() + "\n");
        forwardOrShowError();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        // singleTop: tapping the app icon while the error screen is showing
        // delivers a new intent here instead of recreating the activity.
        // Re-evaluate forwarding (version/clean-exit resets apply) instead
        // of leaving the stale error screen on screen.
        setIntent(intent);
        appendLog(this, "rust-crash.log", "LAUNCHER " + versionLabel() + "\n");
        forwardOrShowError();
    }

    /**
     * Records uncaught Java exceptions in {@code java-crash.log}, then hands
     * them to the previous handler. That handler ends the process; swallowing
     * the error here would leave a frozen app instead of a visible crash.
     */
    private void installCrashHandler() {
        if (crashHandlerInstalled) {
            return;
        }
        crashHandlerInstalled = true;
        final Context appContext = getApplicationContext();
        final Thread.UncaughtExceptionHandler previous =
                Thread.getDefaultUncaughtExceptionHandler();
        Thread.setDefaultUncaughtExceptionHandler((thread, throwable) -> {
            appendLog(appContext, "java-crash.log",
                    "JAVA CRASH:\n" + stackTrace(throwable) + "\n---\n");
            if (previous != null) {
                previous.uncaughtException(thread, throwable);
            }
        });
    }

    /** Drops a log that grew past {@link #MAX_LOG_FILE_BYTES}. */
    private void rotateIfLarge(String name) {
        File dir = getExternalFilesDir(null);
        if (dir == null) {
            return;
        }
        File file = new File(dir, name);
        if (file.exists() && file.length() > MAX_LOG_FILE_BYTES) {
            file.delete();
        }
    }

    private void buildUi() {
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setBackgroundColor(Color.BLACK);
        int padding = 36;
        root.setPadding(padding, padding, padding, padding);

        TextView title = new TextView(this);
        title.setText("StudLume");
        title.setTextColor(Color.WHITE);
        title.setTextSize(36f);
        title.setGravity(Gravity.CENTER);

        status = new TextView(this);
        status.setText("Đang vào game...");
        status.setTextColor(Color.rgb(200, 220, 255));
        status.setTextSize(14f);
        status.setGravity(Gravity.CENTER);

        ScrollView scroll = new ScrollView(this);
        scroll.addView(status);

        retry = new Button(this);
        retry.setText("Thử lại");
        retry.setTextSize(18f);
        retry.setVisibility(Button.GONE);
        retry.setOnClickListener(v -> {
            prefs().edit().putInt(KEY_ATTEMPTS, 0).apply();
            forwardOrShowError();
        });

        root.addView(title);
        root.addView(scroll);
        root.addView(retry);
        setContentView(root);
    }

    private SharedPreferences prefs() {
        return getSharedPreferences(PREFS, MODE_PRIVATE);
    }

    private void forwardOrShowError() {
        SharedPreferences prefs = prefs();
        int attempts = prefs.getInt(KEY_ATTEMPTS, 0);
        long lastAttempt = prefs.getLong(KEY_LAST_ATTEMPT, 0L);
        int versionCode = currentVersionCode();
        int lastVersion = prefs.getInt(KEY_LAST_VERSION, 0);
        if (versionCode > 0 && lastVersion != versionCode
                && (lastVersion != 0 || (attempts > 0 && lastAttempt > 0))) {
            // Preferences survive an APK update: a crash counter stuck on
            // the old build must never block the new one (device log,
            // build 50 -> 51: header line with no attempt line after it).
            // Builds before this fix never wrote KEY_LAST_VERSION, so an
            // absent key with a non-zero counter also means "old build".
            appendLog(this, "rust-crash.log",
                    "LAUNCHER version-change old=" + lastVersion + " new=" + versionCode
                            + " reset-attempts\n");
            attempts = 0;
        }
        File filesDir = getExternalFilesDir(null);
        long aliveAt = filesDir == null ? 0L
                : lastModified(new File(filesDir, "rust-alive.log"));
        if (lastAttempt > 0 && aliveAt > lastAttempt) {
            // Previous launch reached gameplay: reset the failure counter.
            attempts = 0;
        }
        if (attempts >= MAX_ATTEMPTS && !lastLaunchCrashed(lastAttempt)) {
            // The previous launches ended without a panic/fatal signal
            // (user backed out during splash/loading, or Android killed
            // the backgrounded process). That is not a crash loop, so do
            // not lock the user out with the error screen.
            appendLog(this, "rust-crash.log", "LAUNCHER prev-exit-clean reset-attempts\n");
            attempts = 0;
        }
        if (attempts >= MAX_ATTEMPTS) {
            appendLog(this, "rust-crash.log",
                    "LAUNCHER error-screen attempts=" + attempts
                            + " (previous launch crashed; retry resets)\n");
            if (versionCode > 0) {
                prefs.edit().putInt(KEY_LAST_VERSION, versionCode).apply();
            }
            String log = readTail(new File(getExternalFilesDir(null), "rust-crash.log"));
            String javaLog = readTail(new File(getExternalFilesDir(null), "java-crash.log"));
            showError(
                    "StudLume " + versionLabel() + "\n\n"
                            + "App vẫn lỗi khi mở (native).\n\n"
                            + "Log native:\n"
                            + (log.isEmpty() ? "(chưa có log native)" : log)
                            + "\n\nLog Java:\n"
                            + (javaLog.isEmpty() ? "(không có)" : javaLog));
            return;
        }
        appendLog(this, "rust-crash.log", "LAUNCHER attempt=" + (attempts + 1) + "\n");
        SharedPreferences.Editor editor = prefs.edit()
                .putInt(KEY_ATTEMPTS, attempts + 1)
                .putLong(KEY_LAST_ATTEMPT, System.currentTimeMillis());
        if (versionCode > 0) {
            editor.putInt(KEY_LAST_VERSION, versionCode);
        }
        editor.apply();
        try {
            Intent gameIntent = new Intent(this, MainActivity.class);
            gameIntent.putExtras(getIntent());
            startActivity(gameIntent);
            finish();
        } catch (Throwable t) {
            String trace = stackTrace(t);
            appendLog(this, "java-crash.log", "JAVA FORWARD FAILED:\n" + trace + "\n---\n");
            showError("Không mở được màn hình game:\n" + trace);
        }
    }

    /**
     * Whether the previous launch actually crashed, judged from the logs:
     * a `RUST PANIC` / `FATAL SIGNAL` line after the last native `START`
     * milestone, or a Java crash log written since that attempt. A launch
     * that simply ended (back-out during splash, system kill while
     * backgrounded) leaves neither and must not count toward the limit.
     */
    private boolean lastLaunchCrashed(long lastAttempt) {
        File dir = getExternalFilesDir(null);
        if (dir == null) {
            return false;
        }
        String tail = readTail(new File(dir, "rust-crash.log"));
        int start = tail.lastIndexOf("\nSTART ");
        if (start < 0 && tail.startsWith("START ")) {
            start = -1;
        }
        String segment = start >= 0 ? tail.substring(start + 1) : tail;
        if (segment.contains("RUST PANIC") || segment.contains("FATAL SIGNAL")) {
            return true;
        }
        long javaCrashAt = lastModified(new File(dir, "java-crash.log"));
        return lastAttempt > 0 && javaCrashAt > lastAttempt;
    }

    private int currentVersionCode() {
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            return info.versionCode;
        } catch (Exception e) {
            return -1;
        }
    }

    private void showError(String message) {
        status.setText(message);
        retry.setVisibility(Button.VISIBLE);
    }

    private long lastModified(File file) {
        return file.exists() ? file.lastModified() : 0L;
    }

    private String versionLabel() {
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            return info.versionName + " (versionCode " + info.versionCode + ")";
        } catch (Exception e) {
            return "unknown version";
        }
    }

    /** Returns the last {@link #MAX_LOG_BYTES} bytes of the file as text. */
    private String readTail(File file) {
        if (file == null || !file.exists()) {
            return "";
        }
        try (RandomAccessFile raf = new RandomAccessFile(file, "r")) {
            long length = raf.length();
            int toRead = (int) Math.min(length, (long) MAX_LOG_BYTES);
            byte[] bytes = new byte[toRead];
            raf.seek(length - toRead);
            raf.readFully(bytes);
            String text = new String(bytes, StandardCharsets.UTF_8);
            if (length > toRead) {
                // The cut can land mid-line, so start at the next full line.
                int newline = text.indexOf('\n');
                String rest = newline >= 0 ? text.substring(newline + 1) : text;
                return "(log dài, chỉ hiển thị phần cuối)\n" + rest;
            }
            return text;
        } catch (IOException ignored) {
            return "";
        }
    }

    private static void appendLog(Context context, String name, String text) {
        try {
            File dir = context.getExternalFilesDir(null);
            if (dir == null) {
                return;
            }
            try (PrintWriter out = new PrintWriter(new FileWriter(new File(dir, name), true))) {
                out.write(text);
            }
        } catch (IOException ignored) {
            // Diagnostics are best-effort; never crash the entry screen.
        }
    }

    private static String stackTrace(Throwable throwable) {
        java.io.StringWriter writer = new java.io.StringWriter();
        throwable.printStackTrace(new PrintWriter(writer));
        return writer.toString();
    }
}
