import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** Output of the host's `desktop-mcp map`. */
@Serializable
data class ScreenMap(val width: Int, val height: Int, val windows: List<Win>)

@Serializable
data class Win(
    val title: String,
    val kind: String,
    val active: Boolean,
    val accessible: Boolean,
    val rect: Box,
    val items: List<Item>,
)

@Serializable
data class Item(val role: String, val name: String, val rect: Box)

@Serializable
data class Box(val x: Int, val y: Int, val w: Int, val h: Int)

private val json = Json { ignoreUnknownKeys = true }

fun parseScreenMap(text: String): ScreenMap = json.decodeFromString(text)
