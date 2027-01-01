@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.jetbrains.compose.resources.painterResource
import org.jetbrains.compose.resources.stringResource
import remote.agentic.res.*

@Composable
fun Task(model: Model, s: Session, wide: Boolean, modifier: Modifier) {
    var screen by rememberSaveable { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val events = model.events[s.id]
    val activity = remember(events) { activity(events.orEmpty()) }
    Column(modifier.fillMaxHeight()) {
        TopBar(s.title, { model.go(Place.Home) }.takeIf { !wide }) {
            if (model.welcome?.screen == true) {
                TextButton({ screen = !screen }) {
                    Text(stringResource(if (screen) Res.string.see_activity else Res.string.see_screen))
                }
            }
            Symbol(Res.drawable.remove, Res.string.delete) { deleting = true }
        }
        Row(
            Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            StateMark(s.state, 28.dp)
            Column(Modifier.weight(1f)) {
                Text(
                    stringResource(s.state.label),
                    Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    style = MaterialTheme.typography.titleMediumEmphasized,
                )
                Text(
                    s.folder,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.StartEllipsis,
                )
            }
            if (s.state.busy) {
                Button(
                    { model.stop(s.id) },
                    Modifier.heightIn(min = 48.dp),
                    enabled = model.online,
                    colors = ButtonDefaults.buttonColors(MaterialTheme.colorScheme.error, MaterialTheme.colorScheme.onError),
                ) { Text(stringResource(Res.string.stop)) }
            }
        }
        if (screen) {
            ScreenView(model, s.state.busy, Modifier.weight(1f).fillMaxWidth())
            // An answer may depend on what is on the screen.
            activity.requests.firstOrNull()?.let { r ->
                Column(Modifier.heightIn(max = 360.dp).verticalScroll(rememberScrollState()).padding(16.dp)) {
                    RequestCard(model, s, r)
                }
            }
        } else {
            History(model, s, events != null, activity, Modifier.weight(1f).fillMaxWidth())
        }
        Composer(model, s)
    }
    if (deleting) {
        AlertDialog(
            onDismissRequest = { deleting = false },
            title = { Text(stringResource(Res.string.delete_title)) },
            text = { Text(stringResource(Res.string.delete_detail, model.welcome?.host.orEmpty())) },
            confirmButton = {
                Button({ deleting = false; model.remove(s.id) }, enabled = model.online) { Text(stringResource(Res.string.delete)) }
            },
            dismissButton = { TextButton({ deleting = false }) { Text(stringResource(Res.string.cancel)) } },
        )
    }
}

@Composable
private fun History(model: Model, s: Session, loaded: Boolean, a: Activity, modifier: Modifier) {
    val list = rememberLazyListState()
    // Follow along, unless the user has scrolled up to read.
    val atEnd by remember { derivedStateOf { !list.canScrollForward } }
    var follow by remember { mutableStateOf(true) }
    LaunchedEffect(list.isScrollInProgress) { if (!list.isScrollInProgress) follow = atEnd }
    val total = a.items.size + a.requests.size
    LaunchedEffect(total, a.requests.lastOrNull()?.id) {
        if (total > 0 && (follow || a.requests.isNotEmpty())) {
            list.scrollToItem(total - 1)
            follow = true
        }
    }
    if (!loaded) {
        Box(modifier, Alignment.Center) { Text(stringResource(Res.string.loading)) }
        return
    }
    SelectionContainer(modifier) {
        LazyColumn(
            Modifier.fillMaxSize(), list,
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            items(a.items) { Entry(it) }
            items(a.requests, { it.id }) { DisableSelection { RequestCard(model, s, it) } }
        }
    }
}

@Composable
private fun Entry(i: Item) {
    val colours = MaterialTheme.colorScheme
    when (i) {
        is Item.User -> Box(Modifier.fillMaxWidth().padding(start = 40.dp), Alignment.CenterEnd) {
            Surface(shape = MaterialTheme.shapes.extraLarge, color = colours.secondaryContainer) {
                Column(Modifier.padding(horizontal = 20.dp, vertical = 12.dp)) {
                    if (i.text.isNotBlank()) Text(i.text)
                    i.files.forEach {
                        Row(Modifier.padding(top = 4.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                            Icon(painterResource(Res.drawable.attach), null, Modifier.size(16.dp))
                            Text(it, style = MaterialTheme.typography.bodyMedium)
                        }
                    }
                }
            }
        }
        is Item.Said -> Column(Modifier.widthIn(max = 720.dp), Arrangement.spacedBy(8.dp)) {
            blocks(i.text).forEach { b ->
                if (b.code) Code(b.text) else Text(styled(b.text, colours), style = MaterialTheme.typography.bodyLarge)
            }
        }
        is Item.Tool -> Tool(i)
        is Item.Asked -> Column(Modifier.widthIn(max = 720.dp)) {
            i.questions.forEach { q ->
                Text(q.question, style = MaterialTheme.typography.bodyLargeEmphasized)
                Text(i.answers?.get(q.question) ?: stringResource(Res.string.no_answer), color = colours.onSurfaceVariant)
            }
        }
        is Item.Failed -> Surface(shape = MaterialTheme.shapes.large, color = colours.errorContainer) {
            Text(i.text, Modifier.padding(16.dp))
        }
        Item.Interrupted -> Text(stringResource(Res.string.interrupted), color = colours.onSurfaceVariant)
    }
}

/** What Claude did, or wants to do, in plain words. */
@Composable
fun toolName(tool: String): String = when (tool.removePrefix("mcp__desktop__")) {
    "Bash", "PowerShell" -> Res.string.did_bash
    "Write" -> Res.string.did_write
    "Edit", "NotebookEdit" -> Res.string.did_edit
    "Read" -> Res.string.did_read
    "Glob", "Grep" -> Res.string.did_search
    "WebFetch" -> Res.string.did_fetch
    "WebSearch" -> Res.string.did_web
    "Task", "Agent" -> Res.string.did_helper
    "TodoWrite", "TaskCreate", "TaskUpdate" -> Res.string.did_plan
    "read_ui", "screenshot" -> Res.string.did_ui
    "click" -> Res.string.did_click
    "click_at" -> Res.string.did_click_at
    "set_text" -> Res.string.did_set
    "type_text" -> Res.string.did_type
    "press_key" -> Res.string.did_press
    "scroll" -> Res.string.did_scroll
    "focus_window" -> Res.string.did_focus
    "choose_file" -> Res.string.did_choose
    else -> null
}?.let { stringResource(it) } ?: tool

@Composable
private fun Tool(t: Item.Tool) {
    var open by remember { mutableStateOf(false) }
    val colours = MaterialTheme.colorScheme
    Column(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.large)
            .clickable(onClickLabel = stringResource(if (open) Res.string.hide else Res.string.show)) { open = !open }
            .padding(vertical = 4.dp),
    ) {
        Text(toolName(t.tool), style = MaterialTheme.typography.labelLarge, color = colours.onSurfaceVariant)
        if (t.detail.isNotBlank()) {
            Text(
                if (open) t.detail else t.detail.trim().lineSequence().first(),
                style = MaterialTheme.typography.bodyMedium,
                fontFamily = FontFamily.Monospace,
                maxLines = if (open) Int.MAX_VALUE else 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (t.denied || t.ok == false) {
            Text(
                stringResource(if (t.denied) Res.string.said_no else Res.string.failed_tool),
                style = MaterialTheme.typography.labelLarge,
                color = colours.error,
            )
        }
        if (open) {
            Spacer(Modifier.height(8.dp))
            if (t.preview.isNotBlank()) Code(t.preview)
            if (t.ok != null) Code(t.output.ifBlank { stringResource(Res.string.no_output) })
        }
    }
}

@Composable
fun Code(text: String) = Surface(
    Modifier.fillMaxWidth().padding(vertical = 4.dp),
    shape = MaterialTheme.shapes.medium,
    color = MaterialTheme.colorScheme.surfaceContainerHigh,
) {
    Text(
        text.trimEnd(),
        Modifier.horizontalScroll(rememberScrollState()).padding(12.dp),
        style = MaterialTheme.typography.bodySmall,
        fontFamily = FontFamily.Monospace,
        softWrap = false,
    )
}

@Composable
private fun Composer(model: Model, s: Session) {
    val draft = model.draft(s.id)
    val pick = rememberAttach(model, draft)
    Column(Modifier.padding(start = 8.dp, end = 8.dp, bottom = 8.dp), Arrangement.spacedBy(4.dp)) {
        AttachedFiles(draft)
        Row(verticalAlignment = Alignment.Bottom) {
            Box(Modifier.padding(bottom = 4.dp)) {
                Symbol(
                    Res.drawable.attach, Res.string.attach,
                    model.online && draft.files.size < MAX_FILES && draft.sending == null, pick,
                )
            }
            MessageField(draft, Res.string.message, Modifier.weight(1f), 1, null) { model.send(s.id) }
            Box(Modifier.padding(start = 4.dp, bottom = 4.dp)) {
                FilledIconButton({ model.send(s.id) }, enabled = draft.ready) {
                    Icon(painterResource(Res.drawable.send), stringResource(Res.string.send))
                }
            }
        }
    }
}
