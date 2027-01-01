import androidx.compose.runtime.Composable
import io.ktor.client.HttpClient

/** A file the user picked. It is only read when it is needed. */
class Picked(val name: String, val size: Long, val read: suspend () -> ByteArray)

expect fun httpClient(): HttpClient

/** Kept on this device only. Null removes the value. */
expect fun load(key: String): String?
expect fun store(key: String, value: String?)

expect val deviceName: String

/** The address the web app was opened from, including its #. Null in the other apps. */
expect fun takePageAddress(): String?

@Composable
expect fun rememberFilePicker(onPicked: (List<Picked>) -> Unit): () -> Unit

/** The system's own Back button. */
@Composable
expect fun OnBack(enabled: Boolean, back: () -> Unit)
