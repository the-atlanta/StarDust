package dev.stardust.googlebook

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import dev.stardust.googlebook.ui.StardustApp
import dev.stardust.googlebook.ui.theme.StardustTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            StardustTheme {
                StardustApp()
            }
        }
    }
}
