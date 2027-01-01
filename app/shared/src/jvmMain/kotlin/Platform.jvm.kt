import androidx.compose.runtime.Composable
import io.ktor.client.HttpClient
import io.ktor.client.engine.okhttp.OkHttp
import io.ktor.client.plugins.websocket.WebSockets
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.awt.FileDialog
import java.awt.Frame
import java.io.File
import java.net.InetAddress
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.nio.file.attribute.PosixFilePermissions
import java.util.Properties
import java.util.concurrent.TimeUnit

actual fun httpClient() = HttpClient(OkHttp) {
    install(WebSockets)
    engine { config { readTimeout(120, TimeUnit.SECONDS); writeTimeout(120, TimeUnit.SECONDS) } }
}

private val folder = System.getProperty("agenticremote.data")?.let(::File)
    ?: System.getenv("APPDATA")?.let { File(it, "AgenticRemote") }
    ?: File(System.getenv("XDG_CONFIG_HOME") ?: "${System.getProperty("user.home")}/.config", "agenticremote")
private val file = File(folder, "app.properties")
private val saved by lazy { Properties().apply { if (file.exists()) file.reader().use(::load) } }

actual fun load(key: String): String? = saved.getProperty(key)

@Synchronized
actual fun store(key: String, value: String?) {
    if (value == null) saved.remove(key) else saved.setProperty(key, value)
    folder.mkdirs()
    val posix = "posix" in folder.toPath().fileSystem.supportedFileAttributeViews()
    // Only this user may read the access key. Written beside the old file, so a crash cannot lose both.
    val private = PosixFilePermissions.asFileAttribute(PosixFilePermissions.fromString("rw-------"))
    val next = if (posix) Files.createTempFile(folder.toPath(), "app", null, private)
    else Files.createTempFile(folder.toPath(), "app", null)
    Files.newBufferedWriter(next).use { saved.store(it, null) }
    Files.move(next, file.toPath(), StandardCopyOption.REPLACE_EXISTING)
}

actual val deviceName: String
    get() = System.getenv("COMPUTERNAME") ?: runCatching { InetAddress.getLocalHost().hostName }.getOrDefault("Computer")

actual fun takePageAddress(): String? = null

@Composable
actual fun rememberFilePicker(onPicked: (List<Picked>) -> Unit): () -> Unit = {
    val dialog = FileDialog(null as Frame?).apply { isMultipleMode = true; isVisible = true }
    onPicked(dialog.files.map { f -> Picked(f.name, f.length()) { withContext(Dispatchers.IO) { f.readBytes() } } })
}

@Composable
actual fun OnBack(enabled: Boolean, back: () -> Unit) = Unit
