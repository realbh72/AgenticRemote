import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.WindowState
import androidx.compose.ui.window.singleWindowApplication

fun main() = singleWindowApplication(WindowState(size = DpSize(1100.dp, 760.dp)), title = "AgenticRemote") {
    App(isSystemInDarkTheme())
}
