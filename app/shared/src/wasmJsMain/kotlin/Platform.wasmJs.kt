@file:OptIn(ExperimentalWasmJsInterop::class)

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import io.ktor.client.HttpClient
import io.ktor.client.engine.js.Js
import io.ktor.client.plugins.websocket.WebSockets
import kotlinx.browser.document
import kotlinx.browser.localStorage
import kotlinx.browser.window
import kotlinx.coroutines.suspendCancellableCoroutine
import org.khronos.webgl.ArrayBuffer
import org.khronos.webgl.Int8Array
import org.khronos.webgl.toByteArray
import org.w3c.dom.HTMLInputElement
import org.w3c.dom.events.Event as DomEvent
import org.w3c.dom.get
import org.w3c.dom.set
import org.w3c.files.File
import org.w3c.files.FileReader
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

actual fun httpClient() = HttpClient(Js) { install(WebSockets) }

actual fun load(key: String): String? = localStorage[key]
actual fun store(key: String, value: String?) {
    if (value == null) localStorage.removeItem(key) else localStorage[key] = value
}

actual val deviceName: String get() = "Web browser"

actual fun takePageAddress(): String? {
    val l = window.location
    val address = l.origin + l.hash
    // Out of the address bar and history, in case the page is shared.
    if (l.hash.isNotEmpty()) window.history.replaceState(null, "", l.pathname)
    return address
}

private suspend fun read(f: File): ByteArray = suspendCancellableCoroutine { c ->
    val reader = FileReader()
    reader.onload = { c.resume(Int8Array(reader.result!!.unsafeCast<ArrayBuffer>()).toByteArray()) }
    reader.onerror = { c.resumeWithException(IllegalStateException("The file could not be read.")) }
    reader.readAsArrayBuffer(f)
}

@Composable
actual fun rememberFilePicker(onPicked: (List<Picked>) -> Unit): () -> Unit = {
    val input = document.createElement("input") as HTMLInputElement
    input.type = "file"
    input.multiple = true
    // Some browsers ignore, or forget about, a picker that is not in the page.
    input.style.display = "none"
    document.body!!.appendChild(input)
    input.oncancel = { input.remove() }
    input.onchange = {
        input.remove()
        val files = input.files
        onPicked((0 until (files?.length ?: 0)).mapNotNull { files?.item(it) }.map { f ->
            Picked(f.name, f.size.toDouble().toLong()) { read(f) }
        })
    }
    input.click()
}

/** One extra history entry while there is somewhere to go back to. */
@Composable
actual fun OnBack(enabled: Boolean, back: () -> Unit) {
    val now by rememberUpdatedState(back)
    DisposableEffect(enabled) {
        var used = false
        val listener: (DomEvent) -> Unit = { used = true; now() }
        if (enabled) {
            window.history.pushState(null, "", window.location.pathname)
            window.addEventListener("popstate", listener)
        }
        onDispose {
            window.removeEventListener("popstate", listener)
            if (enabled && !used) window.history.back()
        }
    }
}
