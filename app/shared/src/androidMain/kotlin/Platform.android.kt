import android.annotation.SuppressLint
import android.content.Context
import android.os.Build
import android.provider.OpenableColumns
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import io.ktor.client.HttpClient
import io.ktor.client.engine.okhttp.OkHttp
import io.ktor.client.plugins.websocket.WebSockets
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.TimeUnit

/** Set by the activity before anything is shown. Always the application, never an activity. */
@SuppressLint("StaticFieldLeak")
lateinit var appContext: Context

actual fun httpClient() = HttpClient(OkHttp) {
    install(WebSockets)
    engine { config { readTimeout(120, TimeUnit.SECONDS); writeTimeout(120, TimeUnit.SECONDS) } }
}

private val saved by lazy { appContext.getSharedPreferences("agenticremote", Context.MODE_PRIVATE) }

actual fun load(key: String): String? = saved.getString(key, null)
actual fun store(key: String, value: String?) = saved.edit().putString(key, value).apply()

actual val deviceName: String get() = Build.MODEL

actual fun takePageAddress(): String? = null

@Composable
actual fun rememberFilePicker(onPicked: (List<Picked>) -> Unit): () -> Unit {
    val files = LocalContext.current.applicationContext.contentResolver
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        onPicked(uris.map { uri ->
            var name = "file"
            var size = 0L
            files.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use {
                if (it.moveToFirst()) {
                    name = it.getString(0) ?: name
                    size = it.getLong(1)
                }
            }
            Picked(name, size) {
                withContext(Dispatchers.IO) {
                    files.openInputStream(uri)?.use { it.readBytes() } ?: error("The file could not be opened.")
                }
            }
        })
    }
    return { launcher.launch(arrayOf("*/*")) }
}

@Composable
actual fun OnBack(enabled: Boolean, back: () -> Unit) = BackHandler(enabled, back)
