package app.p2pusdtwise;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;

final class Rates {
    private static final String URL_SEARCH =
            "https://p2p.binance.com/bapi/c2c/v2/friendly/c2c/adv/search";

    static final class Offer {
        final double price;
        final String merchant;

        Offer(double price, String merchant) {
            this.price = price;
            this.merchant = merchant;
        }
    }

    /** Cheapest tradable offer, or null when the API returns none. */
    static Offer fetchCheapest() throws IOException, JSONException {
        JSONObject body = new JSONObject()
                .put("fiat", Config.FIAT)
                .put("asset", "USDT")
                .put("tradeType", "BUY")
                .put("payTypes", new JSONArray().put(Config.PAY))
                .put("page", 1)
                .put("rows", 20)
                .put("publisherType", "merchant")
                .put("countries", new JSONArray().put(Config.COUNTRY))
                .put("filterType", "tradable")
                .put("proMerchantAds", false)
                .put("shieldMerchantAds", false);

        HttpURLConnection c = (HttpURLConnection) new URL(URL_SEARCH).openConnection();
        try {
            c.setRequestMethod("POST");
            c.setConnectTimeout(15000);
            c.setReadTimeout(15000);
            c.setDoOutput(true);
            c.setRequestProperty("Content-Type", "application/json");
            c.setRequestProperty("User-Agent", "Mozilla/5.0");
            try (OutputStream os = c.getOutputStream()) {
                os.write(body.toString().getBytes(StandardCharsets.UTF_8));
            }
            if (c.getResponseCode() != 200) {
                throw new IOException("HTTP " + c.getResponseCode());
            }
            JSONArray data = new JSONObject(readAll(c.getInputStream())).optJSONArray("data");
            if (data == null) return null;

            Offer best = null;
            for (int i = 0; i < data.length(); i++) {
                JSONObject o = data.getJSONObject(i);
                JSONObject adv = o.getJSONObject("adv");
                if (!adv.optBoolean("isTradable", true)) continue;
                double p = Double.parseDouble(adv.getString("price"));
                if (best == null || p < best.price) {
                    best = new Offer(p, o.optJSONObject("advertiser") == null
                            ? "" : o.getJSONObject("advertiser").optString("nickName", ""));
                }
            }
            return best;
        } catch (NumberFormatException e) {
            throw new JSONException("bad price: " + e.getMessage());
        } finally {
            c.disconnect();
        }
    }

    private static String readAll(InputStream in) throws IOException {
        try (InputStream is = in) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            int n;
            while ((n = is.read(buf)) > 0) out.write(buf, 0, n);
            return out.toString("UTF-8");
        }
    }

    private Rates() {}
}
