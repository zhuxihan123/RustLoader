package org.rustloader.android;

import android.app.Activity;
import android.content.Intent;
import android.os.Process;
import android.util.Log;

/** Runs the Activity launch and process exit in one Android UI callback. */
public final class WorkshopRestart implements Runnable {
    private final Activity activity;

    private WorkshopRestart(Activity activity) {
        this.activity = activity;
    }

    public static void request(Activity activity) {
        activity.runOnUiThread(new WorkshopRestart(activity));
    }

    @Override
    public void run() {
        if (activity.isFinishing() || !activity.hasWindowFocus()) {
            return;
        }
        Intent launch = Intent.makeRestartActivityTask(activity.getComponentName());
        try {
            activity.startActivity(launch);
        } catch (RuntimeException error) {
            Log.e("RustLoader", "Workshop restart request failed", error);
            return;
        }
        // Keep both operations on the UI thread so this process cannot consume
        // the new Activity's launch callback between them.
        Process.killProcess(Process.myPid());
    }
}
