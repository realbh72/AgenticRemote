import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonPrimitive

@Serializable
data class Option(val label: String, val description: String = "")

@Serializable
data class Question(val question: String, val header: String = "", val options: List<Option>, val multiSelect: Boolean = false)

/** One thing to show in a task's activity list. */
sealed interface Item {
    data class User(val text: String, val files: List<String>) : Item
    data class Said(val text: String) : Item
    data class Tool(
        val id: String, val tool: String, val detail: String, val preview: String,
        val ok: Boolean? = null, val output: String = "", val denied: Boolean = false,
    ) : Item
    data class Asked(val questions: List<Question>, val answers: Map<String, String>?) : Item
    data class Failed(val text: String) : Item
    data object Interrupted : Item
}

/** Something Claude is waiting for. */
sealed interface Request {
    val id: String

    data class Approval(
        override val id: String, val tool: String, val detail: String, val preview: String,
        val why: String, val app: String?, val rules: List<String>?,
    ) : Request

    data class Questions(override val id: String, val questions: List<Question>) : Request
}

data class Activity(val items: List<Item>, val requests: List<Request>)

/** Turn the host's event log into what the screen shows. */
fun activity(events: List<Event>): Activity {
    val items = mutableListOf<Item>()
    val requests = linkedMapOf<String, Request>()
    val tools = mutableMapOf<String, String>() // Request to tool call.
    fun change(id: String, f: (Item.Tool) -> Item.Tool) {
        val i = items.indexOfLast { it is Item.Tool && it.id == id }
        if (i >= 0) items[i] = f(items[i] as Item.Tool)
    }
    for (e in events) {
        val d = e.data
        when (d.text("kind")) {
            "user" -> items += Item.User(
                d.text("text"),
                d.list("files").orEmpty().map { (it as kotlinx.serialization.json.JsonObject).text("name") },
            )
            "text" -> items += Item.Said(d.text("text"))
            "tool" -> items += Item.Tool(d.text("tool_id"), d.text("tool"), d.text("detail"), d.text("preview"))
            "result" -> change(d.text("tool_id")) {
                it.copy(ok = (d["ok"] as? JsonPrimitive)?.booleanOrNull, output = d.text("text"))
            }
            "approval" -> {
                val id = d.text("request")
                tools[id] = d.text("tool_id")
                requests[id] = Request.Approval(
                    id, d.text("tool"), d.text("detail"), d.text("preview"), d.text("why"),
                    d.text("app").ifEmpty { null },
                    d.list("session_rule")?.map { it.jsonPrimitive.contentOrNull.orEmpty() },
                )
            }
            "question" -> {
                val id = d.text("request")
                val all = d["questions"]?.let { json.decodeFromJsonElement<List<Question>>(it) }.orEmpty()
                requests[id] = Request.Questions(id, all)
            }
            "answered" -> {
                val id = d.text("request")
                val request = requests.remove(id)
                val denied = d.text("decision") == "deny"
                if (denied) tools[id]?.let { tool -> change(tool) { it.copy(denied = true) } }
                if (request is Request.Questions) {
                    val answers = d["answers"]?.let { json.decodeFromJsonElement<Map<String, String>>(it) }.orEmpty()
                    items += Item.Asked(request.questions, answers.ifEmpty { null })
                }
            }
            "error" -> items += Item.Failed(d.text("text"))
            "interrupted" -> items += Item.Interrupted
        }
    }
    return Activity(items, requests.values.toList())
}
