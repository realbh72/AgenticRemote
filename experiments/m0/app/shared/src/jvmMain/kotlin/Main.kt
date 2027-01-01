import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.ui.window.singleWindowApplication

fun main() = singleWindowApplication(title = "AgenticRemote M0") { App(isSystemInDarkTheme()) }
