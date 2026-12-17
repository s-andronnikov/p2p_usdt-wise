package app.p2pusdtwise;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import java.util.Locale;

public class MainActivity extends Activity {
    private TextView status;

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER_HORIZONTAL);
        int pad = (int) (24 * getResources().getDisplayMetrics().density);
        root.setPadding(pad, pad * 2, pad, pad);

        status = new TextView(this);
        status.setTextSize(36);
        status.setGravity(Gravity.CENTER);
        root.addView(status);

        TextView hint = new TextView(this);
        hint.setText("Alert when the cheapest offer drops below:");
        hint.setPadding(0, pad, 0, 0);
        root.addView(hint);

        EditText threshold = new EditText(this);
        threshold.setInputType(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL);
        threshold.setText(String.format(Locale.US, "%.3f", Config.threshold(this)));
        root.addView(threshold);

        Button save = new Button(this);
        save.setText("Save");
        save.setOnClickListener(v -> {
            try {
                float t = Float.parseFloat(threshold.getText().toString().replace(',', '.'));
                Config.prefs(this).edit().putFloat("threshold", t).putBoolean("alerted", false).apply();
                RateWidget.refreshAll(this);
                Toast.makeText(this, "Saved", Toast.LENGTH_SHORT).show();
            } catch (NumberFormatException e) {
                Toast.makeText(this, "Invalid number", Toast.LENGTH_SHORT).show();
            }
        });
        root.addView(save);

        setContentView(root);

        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, 1);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        float price = Config.prefs(this).getFloat("price", 0f);
        status.setText(price > 0f ? RateWidget.format(price) : "—");
        RateService.tryStart(this);
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] perms, int[] results) {
        RateService.tryStart(this);
    }
}
