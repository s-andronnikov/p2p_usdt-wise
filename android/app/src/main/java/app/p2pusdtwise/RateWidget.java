package app.p2pusdtwise;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.widget.RemoteViews;

import java.util.Locale;

public class RateWidget extends AppWidgetProvider {

    static String format(float price) {
        return String.format(Locale.US, "$%.3f", price);
    }

    static void refreshAll(Context ctx) {
        AppWidgetManager m = AppWidgetManager.getInstance(ctx);
        int[] ids = m.getAppWidgetIds(new ComponentName(ctx, RateWidget.class));
        if (ids.length > 0) render(ctx, m, ids);
    }

    static void render(Context ctx, AppWidgetManager m, int[] ids) {
        SharedPreferences p = Config.prefs(ctx);
        float price = p.getFloat("price", 0f);
        long ts = p.getLong("ts", 0L);
        boolean stale = System.currentTimeMillis() - ts > Config.STALE_MS;

        RemoteViews v = new RemoteViews(ctx.getPackageName(), R.layout.widget);
        if (price <= 0f) {
            v.setTextViewText(R.id.price, "—");
            v.setTextColor(R.id.price, Color.parseColor("#99FFFFFF"));
        } else {
            v.setTextViewText(R.id.price, format(price));
            int color = stale ? Color.parseColor("#99FFFFFF")
                    : price < Config.threshold(ctx) ? Color.parseColor("#FF5252")
                    : Color.parseColor("#2ECC71");
            v.setTextColor(R.id.price, color);
        }
        v.setOnClickPendingIntent(R.id.root, PendingIntent.getActivity(
                ctx, 0, new Intent(ctx, MainActivity.class),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT));
        m.updateAppWidget(ids, v);
    }

    @Override
    public void onUpdate(Context ctx, AppWidgetManager m, int[] ids) {
        render(ctx, m, ids);
        RateService.tryStart(ctx);
    }

    @Override
    public void onEnabled(Context ctx) {
        RateService.tryStart(ctx);
    }
}
