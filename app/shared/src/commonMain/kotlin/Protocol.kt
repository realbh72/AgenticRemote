import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive

/** Messages shared with the host. Documented in docs/PROTOCOL.md. */
const val PROTOCOL = 1

val json = Json {
    ignoreUnknownKeys = true
    encodeDefaults = true
    explicitNulls = false
}

@Serializable
enum class Level { @SerialName("ask") Ask, @SerialName("edits") Edits, @SerialName("full") Full }

@Serializable
enum class State {
    @SerialName("working") Working, @SerialName("waiting") Waiting, @SerialName("done") Done,
    @SerialName("failed") Failed, @SerialName("stopped") Stopped;

    val busy get() = this == Working || this == Waiting
}

@Serializable
enum class Decision { @SerialName("once") Once, @SerialName("session") Session, @SerialName("deny") Deny }

@Serializable
data class Session(
    val id: String, val title: String, val folder: String, val level: Level, val apps: Boolean,
    val state: State, val created: Long, val updated: Long,
)

@Serializable
data class Event(val seq: Long, val time: Long, val data: JsonObject)

@Serializable
data class Device(val id: String, val name: String, val created: Long, val seen: Long)

@Serializable
sealed interface FromApp {
    @Serializable @SerialName("hello")
    data class Hello(val token: String) : FromApp

    @Serializable @SerialName("start")
    data class Start(
        val id: String, val text: String, val files: List<String>, val folder: String,
        val level: Level, val apps: Boolean, val trust: Boolean? = null,
    ) : FromApp

    @Serializable @SerialName("send")
    data class Send(val id: String, val session: String, val text: String, val files: List<String>) : FromApp

    @Serializable @SerialName("open")
    data class Open(val session: String, val after: Long) : FromApp

    @Serializable @SerialName("answer")
    data class Answer(
        val id: String, val session: String, val request: String, val decision: Decision,
        val answers: Map<String, String> = emptyMap(),
    ) : FromApp

    @Serializable @SerialName("stop")
    data class Stop(val session: String) : FromApp

    @Serializable @SerialName("remove")
    data class Remove(val session: String) : FromApp

    @Serializable @SerialName("browse")
    data class Browse(val path: String?) : FromApp

    @Serializable @SerialName("devices")
    data object Devices : FromApp

    @Serializable @SerialName("revoke")
    data class Revoke(val device: String) : FromApp
}

@Serializable
sealed interface ToApp {
    @Serializable @SerialName("welcome")
    data class Welcome(
        val version: Int, val host: String, val device: String, val claude: String? = null, val home: String,
        val screen: Boolean, @SerialName("max_file") val maxFile: Long,
        val folders: List<String>, val sessions: List<Session>,
    ) : ToApp

    @Serializable @SerialName("beat")
    data object Beat : ToApp

    @Serializable @SerialName("received")
    data class Received(val id: String) : ToApp

    @Serializable @SerialName("session")
    data class SessionChanged(val session: Session) : ToApp

    @Serializable @SerialName("removed")
    data class Removed(val session: String) : ToApp

    @Serializable @SerialName("event")
    data class Happened(val session: String, val seq: Long, val time: Long, val data: JsonObject) : ToApp

    @Serializable @SerialName("events")
    data class Events(val session: String, val events: List<Event>) : ToApp

    @Serializable @SerialName("trust")
    data class Trust(val id: String, val folder: String, val found: List<String>) : ToApp

    @Serializable @SerialName("folder")
    data class Folder(val path: String, val parent: String? = null, val folders: List<String>) : ToApp

    @Serializable @SerialName("devices")
    data class Devices(val devices: List<Device>) : ToApp

    @Serializable @SerialName("problem")
    data class Problem(val code: String, val detail: String, val id: String? = null) : ToApp
}

@Serializable
data class Paired(val token: String, val host: String)

@Serializable
data class Failure(val code: String, val detail: String)

@Serializable
data class Uploaded(val id: String, val name: String, val size: Long)

@Serializable
data class Rect(val x: Int, val y: Int, val w: Int, val h: Int)

@Serializable
data class Control(val role: String, val name: String)

@Serializable
data class HostWindow(
    val title: String, val app: String, val active: Boolean, val rect: Rect,
    val accessible: Boolean, val items: List<Control>,
)

@Serializable
data class HostScreen(
    val width: Int, val height: Int, val windows: List<HostWindow>, val time: Long,
    val picture: String, val summary: String? = null,
)

fun JsonObject.text(key: String): String = (this[key] as? JsonElement)?.let { runCatching { it.jsonPrimitive.contentOrNull }.getOrNull() }.orEmpty()

fun JsonObject.list(key: String): JsonArray? = this[key] as? JsonArray
