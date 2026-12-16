package dev.itsthazg.studlume;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Temporary entry screen.
 *
 * <p>This plain framework activity has no native dependency, so the app
 * always opens to this screen first. The button starts the game activity.
 */
public class LauncherActivity extends Activity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setBackgroundColor(Color.rgb(15, 61, 145));
        int padding = 48;
        root.setPadding(padding, padding, padding, padding);

        TextView title = new TextView(this);
        title.setText("StudLume");
        title.setTextColor(Color.WHITE);
        title.setTextSize(42f);
        title.setGravity(Gravity.CENTER);

        TextView subtitle = new TextView(this);
        subtitle.setText("Chạm nút bên dưới để vào game");
        subtitle.setTextColor(Color.rgb(200, 220, 255));
        subtitle.setTextSize(18f);
        subtitle.setGravity(Gravity.CENTER);

        Button play = new Button(this);
        play.setText("Vào game");
        play.setTextSize(20f);
        play.setOnClickListener(
                v -> startActivity(new Intent(this, MainActivity.class)));

        root.addView(title);
        root.addView(subtitle);
        root.addView(play);
        setContentView(root);
    }
}
