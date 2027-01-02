package dev.gembala.mobile

import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    tapped(intent)
    dropShots(0)
    // an edge-to-edge window isn't resized for the keyboard: shrink the page instead of letting it slide under the status bar
    ViewCompat.setOnApplyWindowInsetsListener(findViewById<View>(android.R.id.content)) { v, insets ->
      v.setPadding(0, 0, 0, insets.getInsets(WindowInsetsCompat.Type.ime()).bottom)
      insets
    }
  }

  // TECH 87.3: the camera's own file, with place and time in it, stays in this app's folder after the page has drawn it
  // again. Ten minutes is long enough for a photo that is being taken or read right now.
  override fun onStop() {
    super.onStop()
    dropShots(10 * 60 * 1000)
  }

  private fun dropShots(age: Long) {
    val old = System.currentTimeMillis() - age
    getExternalFilesDir(Environment.DIRECTORY_PICTURES)?.listFiles()?.filter { it.lastModified() <= old }?.forEach { it.delete() }
  }

  // TECH 79.8: the Rust side asks for the notification permission through here; only an Activity can put the question
  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    tapped(intent)
    if (intent.getStringExtra("ask") == "android.permission.POST_NOTIFICATIONS" && Build.VERSION.SDK_INT >= 33) {
      requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS"), 7)
    }
  }

  // a tapped notice names its machine and pane; the page asks for it (`notify_take`) when it is shown again
  private fun tapped(intent: Intent?) {
    val open = intent?.getStringExtra("open") ?: return
    getSharedPreferences("kabar", MODE_PRIVATE).edit().putString("open", open).apply()
    intent.removeExtra("open")
  }

  // the theme can change while the app is open (`uiMode` is in configChanges): the status bar icons follow it
  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    enableEdgeToEdge()
  }
}
