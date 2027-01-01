import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import io.ktor.client.plugins.websocket.webSocketSession
import io.ktor.client.request.bearerAuth
import io.ktor.client.request.get
import io.ktor.client.request.parameter
import io.ktor.client.request.post
import io.ktor.client.request.setBody
import io.ktor.client.statement.HttpResponse
import io.ktor.client.statement.bodyAsText
import io.ktor.http.ContentType
import io.ktor.http.contentType
import io.ktor.http.isSuccess
import io.ktor.websocket.Frame
import io.ktor.websocket.readText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

const val MAX_FILES = 10

@OptIn(ExperimentalUuidApi::class)
private fun newId() = Uuid.random().toString()

/** A problem the host reported, such as `wrong_code`. */
class HostException(val code: String, detail: String) : Exception(detail)

data class Account(val url: String, val token: String, val host: String)

sealed interface Place {
    data object Home : Place
    data object New : Place
    data object Settings : Place
    data class Task(val id: String) : Place
}

class Attachment(val name: String, val size: Long) {
    var id by mutableStateOf<String?>(null)
    var problem by mutableStateOf<String?>(null)
}

/** A message that has not been sent yet. */
class Draft(text: String) {
    val text = TextFieldState(text)
    val files = mutableStateListOf<Attachment>()
    var sending by mutableStateOf<String?>(null)
    val ready get() = sending == null && files.all { it.id != null } && (text.text.isNotBlank() || files.isNotEmpty())
}

/** Everything the screens show, kept up to date by one connection to the host. */
class Model(private val scope: CoroutineScope) {
    private val http = httpClient()
    private var connection: Job? = null
    private var outgoing: Channel<FromApp>? = null

    /** Messages the host has not confirmed. Sent again after reconnecting. */
    private val unconfirmed = linkedMapOf<String, FromApp>()

    /** Tasks whose history has been asked for. Their live events are in that answer too. */
    private val catchingUp = mutableSetOf<String>()

    var account by mutableStateOf(loadAccount()); private set
    var online by mutableStateOf(false); private set
    var welcome by mutableStateOf<ToApp.Welcome?>(null); private set
    var place by mutableStateOf<Place>(Place.Home); private set
    val sessions = mutableStateMapOf<String, Session>()
    val events = mutableStateMapOf<String, List<Event>>()
    val answering = mutableStateListOf<String>()
    var browsing by mutableStateOf<ToApp.Folder?>(null); private set
    var devices by mutableStateOf<List<Device>?>(null); private set
    var trust by mutableStateOf<ToApp.Trust?>(null); private set
    private var trusting: FromApp.Start? = null
    var problem by mutableStateOf<ToApp.Problem?>(null)

    var folder by mutableStateOf<String?>(null)
    var level by mutableStateOf(Level.Ask)
    var apps by mutableStateOf(false)
    private val drafts = mutableMapOf<String, Draft>()

    init {
        account?.let(::connect)
    }

    private fun loadAccount(): Account? {
        return Account(load("url") ?: return null, load("token") ?: return null, load("host").orEmpty())
    }

    suspend fun pair(url: String, code: String) {
        val reply = http.post("$url/v1/pair") {
            contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("code", code); put("name", deviceName) }.toString())
        }.checked()
        val paired = json.decodeFromString<Paired>(reply)
        store("url", url)
        store("token", paired.token)
        store("host", paired.host)
        problem = null
        account = Account(url, paired.token, paired.host).also(::connect)
    }

    private suspend fun HttpResponse.checked(): String {
        val text = bodyAsText()
        if (status.isSuccess()) return text
        val f = runCatching { json.decodeFromString<Failure>(text) }.getOrNull()
        throw HostException(f?.code ?: "failed", f?.detail ?: "$status")
    }

    /** Stop using this computer. */
    fun leave(tellHost: Boolean) {
        val (a, me) = account to welcome?.device
        val queue = outgoing
        if (tellHost && a != null && me != null) queue?.trySend(FromApp.Revoke(me))
        val old = connection
        scope.launch {
            if (tellHost) delay(500) // Let that message go first.
            old?.cancel()
        }
        connection = null
        for (key in listOf("url", "token", "host", "open")) store(key, null)
        account = null
        online = false
        welcome = null
        place = Place.Home
        sessions.clear()
        events.clear()
        unconfirmed.clear()
        answering.clear()
        devices = null
    }

    private fun connect(a: Account) {
        connection?.cancel()
        connection = scope.launch {
            var wait = 500L
            while (true) {
                try {
                    stayConnected(a) { wait = 500 }
                } catch (_: Throwable) {
                    currentCoroutineContext().ensureActive() // We were told to stop.
                }
                online = false
                delay(wait)
                wait = (wait * 2).coerceAtMost(5000)
            }
        }
    }

    private suspend fun stayConnected(a: Account, connected: () -> Unit) {
        val socket = withTimeout(15_000) { http.webSocketSession("ws" + a.url.removePrefix("http") + "/v1/live") }
        val queue = Channel<FromApp>(Channel.UNLIMITED)
        val sender = scope.launch {
            try {
                for (m in queue) socket.send(Frame.Text(json.encodeToString(FromApp.serializer(), m)))
            } catch (_: Throwable) {
                currentCoroutineContext().ensureActive()
                socket.cancel()
            }
        }
        try {
            queue.send(FromApp.Hello(a.token))
            while (true) {
                // The host sends something at least every 20 seconds.
                val frame = withTimeout(50_000) { socket.incoming.receive() } as? Frame.Text ?: continue
                val message = try {
                    json.decodeFromString(ToApp.serializer(), frame.readText())
                } catch (_: SerializationException) {
                    continue // From a newer host.
                }
                if (message is ToApp.Welcome) {
                    connected()
                    outgoing = queue
                }
                receive(message)
            }
        } finally {
            if (outgoing === queue) outgoing = null
            sender.cancel()
            socket.cancel()
        }
    }

    private fun receive(m: ToApp) {
        when (m) {
            is ToApp.Welcome -> {
                welcome = m
                store("host", m.host)
                sessions.clear()
                m.sessions.associateByTo(sessions) { it.id }
                if (folder == null) folder = m.folders.firstOrNull() ?: m.home
                if (!m.screen) apps = false
                online = true
                catchingUp.clear()
                if (place == Place.Home) load("open")?.takeIf { it in sessions }?.let { place = Place.Task(it) }
                (place as? Place.Task)?.let { if (it.id !in sessions && it.id !in unconfirmed) go(Place.Home) }
                (events.keys + listOfNotNull((place as? Place.Task)?.id)).forEach(::catchUp)
                unconfirmed.values.forEach { outgoing?.trySend(it) }
                if (place == Place.Settings) outgoing?.trySend(FromApp.Devices)
            }
            is ToApp.Received -> {
                val sent = unconfirmed.remove(m.id)
                drafts.entries.find { it.value.sending == m.id }?.let { (key, d) ->
                    d.text.clearText()
                    d.files.clear()
                    d.sending = null
                    store("draft$key", null)
                }
                if (sent is FromApp.Start) go(Place.Task(m.id))
            }
            is ToApp.SessionChanged -> sessions[m.session.id] = m.session
            is ToApp.Removed -> {
                sessions.remove(m.session)
                events.remove(m.session)
                if (place == Place.Task(m.session)) go(Place.Home)
            }
            is ToApp.Happened -> if (m.session in events && m.session !in catchingUp) {
                add(m.session, listOf(Event(m.seq, m.time, m.data)))
            }
            is ToApp.Events -> {
                catchingUp -= m.session
                add(m.session, m.events)
            }
            is ToApp.Trust -> {
                trusting = unconfirmed.remove(m.id) as? FromApp.Start
                trust = m
            }
            is ToApp.Folder -> browsing = m
            is ToApp.Devices -> devices = m.devices
            is ToApp.Problem -> {
                m.id?.let { id ->
                    (unconfirmed.remove(id) as? FromApp.Answer)?.let { answering -= it.request }
                    drafts.values.find { it.sending == id }?.sending = null
                }
                if (m.code == "not_paired") leave(tellHost = false)
                problem = m
            }
            ToApp.Beat -> {}
        }
    }

    private fun add(session: String, new: List<Event>) {
        val old = events[session].orEmpty()
        // A live event can arrive again just after the history that includes it.
        val last = old.lastOrNull()?.seq ?: 0
        events[session] = old + new.filter { it.seq > last }
        new.filter { it.data.text("kind") == "answered" }.forEach { answering -= it.data.text("request") }
    }

    private fun catchUp(session: String) {
        if (outgoing?.trySend(FromApp.Open(session, events[session]?.lastOrNull()?.seq ?: 0))?.isSuccess == true) {
            catchingUp += session
        }
    }

    private fun post(id: String, m: FromApp) {
        unconfirmed[id] = m
        outgoing?.trySend(m)
    }

    fun go(to: Place) {
        place = to
        store("open", (to as? Place.Task)?.id)
        if (to is Place.Task && to.id !in events) catchUp(to.id)
        if (to == Place.Settings) outgoing?.trySend(FromApp.Devices)
    }

    /** The unsent message for a task, or for a new one. */
    @OptIn(FlowPreview::class)
    fun draft(session: String?): Draft {
        val key = session.orEmpty()
        return drafts.getOrPut(key) {
            Draft(load("draft$key").orEmpty()).also { d ->
                scope.launch {
                    snapshotFlow { d.text.text.toString() }.debounce(300).collect { text ->
                        store("draft$key", text.ifEmpty { null })
                    }
                }
            }
        }
    }

    fun attach(d: Draft, picked: List<Picked>, tooLarge: String) {
        val a = account ?: return
        for (p in picked.take(MAX_FILES - d.files.size)) {
            val file = Attachment(p.name, p.size)
            d.files += file
            if (p.size > (welcome?.maxFile ?: Long.MAX_VALUE)) {
                file.problem = tooLarge
                continue
            }
            scope.launch {
                try {
                    val bytes = p.read()
                    val reply = http.post("${a.url}/v1/files") {
                        bearerAuth(a.token)
                        parameter("name", p.name)
                        parameter("sha256", sha256(bytes))
                        setBody(bytes)
                    }.checked()
                    file.id = json.decodeFromString<Uploaded>(reply).id
                } catch (e: Throwable) {
                    currentCoroutineContext().ensureActive()
                    file.problem = e.message ?: "$e"
                }
            }
        }
    }

    fun start() {
        val d = draft(null)
        val id = newId()
        d.sending = id
        post(id, FromApp.Start(id, d.text.text.toString(), d.files.mapNotNull { it.id }, folder ?: return, level, apps))
    }

    fun answerTrust(choice: Boolean?) {
        val m = trusting
        trust = null
        trusting = null
        if (m == null || choice == null) draft(null).sending = null else post(m.id, m.copy(trust = choice))
    }

    fun send(session: String) {
        val d = draft(session)
        val id = newId()
        d.sending = id
        post(id, FromApp.Send(id, session, d.text.text.toString(), d.files.mapNotNull { it.id }))
    }

    fun answer(session: String, request: String, decision: Decision, answers: Map<String, String> = emptyMap()) {
        if (request in answering) return
        answering += request
        val id = newId()
        post(id, FromApp.Answer(id, session, request, decision, answers))
    }

    fun stop(session: String) = tell(FromApp.Stop(session))
    fun remove(session: String) = tell(FromApp.Remove(session))
    fun revoke(device: String) = tell(FromApp.Revoke(device))
    fun browse(path: String?) = tell(FromApp.Browse(path))
    fun stopBrowsing() { browsing = null }

    private fun tell(m: FromApp) { outgoing?.trySend(m) }

    suspend fun screen(summary: Boolean): HostScreen {
        val a = account ?: throw HostException("not_paired", "")
        val reply = if (summary) http.post("${a.url}/v1/screen/summary") { bearerAuth(a.token) }
        else http.get("${a.url}/v1/screen") { bearerAuth(a.token) }
        return json.decodeFromString(reply.checked())
    }
}
