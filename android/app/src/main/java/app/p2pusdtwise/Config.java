package app.p2pusdtwise;

import android.content.Context;
import android.content.SharedPreferences;

final class Config {
    static final String FIAT = "USD";
    static final String PAY = "Wise";
    static final String COUNTRY = "UA";
    static final long INTERVAL_MS = 5 * 60 * 1000L;
    static final long STALE_MS = 15 * 60 * 1000L;
    static final float DEFAULT_THRESHOLD = 1.010f;

    private static final String PREFS = "state";

    static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }

    static float threshold(Context c) {
        return prefs(c).getFloat("threshold", DEFAULT_THRESHOLD);
    }

    private Config() {}
}
