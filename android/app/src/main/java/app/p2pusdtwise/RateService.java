package app.p2pusdtwise;

import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ServiceInfo;
import android.os.IBinder;
import android.os.PowerManager;
import android.os.SystemClock;
import android.util.Log;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public class RateService extends Service {
    private static final String TAG = "RateService";
    private static final String CH_STATUS = "status";
    private static final String CH_ALERT = "alert";
    private static final int ID_STATUS = 1;
    private static final int ID_ALERT = 2;

    private final ExecutorService io = Executors.newSingleThreadExecutor();

    static void tryStart(Context ctx) {
        try {
            ctx.startForegroundService(new Intent(ctx, RateService.class));
        } catch (RuntimeException e) {
            // Android 12+ refuses FGS starts from the background; the next widget update,
            // boot, or opening the app starts it.
            Log.w(TAG, "cannot start service now: " + e);
        }
    }

    @Override
    public void onCreate() {
        super.onCreate();
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(
                CH_STATUS, "Current rate", NotificationManager.IMPORTANCE_MIN));
        nm.createNotificationChannel(new NotificationChannel(
                CH_ALERT, "Price alert", NotificationManager.IMPORTANCE_HIGH));
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        startForeground(ID_STATUS, statusNotification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
        scheduleNext();

        PowerManager.WakeLock wl = getSystemService(PowerManager.class)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "p2pusdtwise:fetch");
        wl.acquire(30_000L);
        io.execute(() -> {
            try {
                refresh();
            } finally {
                if (wl.isHeld()) wl.release();
            }
        });
        return START_STICKY;
    }

    private void scheduleNext() {
        PendingIntent pi = PendingIntent.getForegroundService(this, 0,
                new Intent(this, RateService.class),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        getSystemService(AlarmManager.class).setAndAllowWhileIdle(
                AlarmManager.ELAPSED_REALTIME_WAKEUP,
                SystemClock.elapsedRealtime() + Config.INTERVAL_MS, pi);
    }

    private void refresh() {
        SharedPreferences p = Config.prefs(this);
        try {
            Rates.Offer o = Rates.fetchCheapest();
            if (o == null) return;
            float price = (float) o.price;
            p.edit().putFloat("price", price).putString("merchant", o.merchant)
                    .putLong("ts", System.currentTimeMillis()).apply();
            checkAlert(p, price, o.merchant);
        } catch (Exception e) {
            Log.w(TAG, "fetch failed: " + e);
        }
        RateWidget.refreshAll(this);
        getSystemService(NotificationManager.class).notify(ID_STATUS, statusNotification());
    }

    private void checkAlert(SharedPreferences p, float price, String merchant) {
        float threshold = Config.threshold(this);
        boolean alerted = p.getBoolean("alerted", false);
        if (price < threshold) {
            if (alerted) return;
            p.edit().putBoolean("alerted", true).apply();
            Notification n = new Notification.Builder(this, CH_ALERT)
                    .setSmallIcon(R.drawable.ic_stat)
                    .setContentTitle("USDT " + RateWidget.format(price) + " < " + String.format("%.3f", threshold))
                    .setContentText(merchant.isEmpty() ? "via " + Config.PAY : merchant + " · via " + Config.PAY)
                    .setContentIntent(openApp())
                    .setAutoCancel(true)
                    .build();
            getSystemService(NotificationManager.class).notify(ID_ALERT, n);
        } else if (alerted) {
            p.edit().putBoolean("alerted", false).apply();
        }
    }

    private Notification statusNotification() {
        float price = Config.prefs(this).getFloat("price", 0f);
        return new Notification.Builder(this, CH_STATUS)
                .setSmallIcon(R.drawable.ic_stat)
                .setContentTitle(price > 0f ? RateWidget.format(price) + "/USDT" : "USDT via " + Config.PAY)
                .setContentIntent(openApp())
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
                .build();
    }

    private PendingIntent openApp() {
        return PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    @Override
    public void onDestroy() {
        io.shutdown();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
