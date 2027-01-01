@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.painterResource
import org.jetbrains.compose.resources.stringResource
import remote.agentic.res.*

@Composable
fun NewTask(model: Model, wide: Boolean, modifier: Modifier) {
    val draft = model.draft(null)
    Column(modifier.fillMaxHeight()) {
        TopBar(stringResource(Res.string.new_task), { model.go(Place.Home) }.takeIf { !wide })
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()).widthIn(max = 720.dp).padding(horizontal = 16.dp),
            Arrangement.spacedBy(12.dp),
        ) {
            MessageField(draft, Res.string.goal, Modifier.fillMaxWidth(), 4, stringResource(Res.string.goal_hint), model::start)
            Attachments(model, draft)
            Title(Res.string.folder)
            Text(model.folder.orEmpty(), style = MaterialTheme.typography.bodyLargeEmphasized)
            Detail(Res.string.folder_detail)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                model.welcome?.folders.orEmpty().filter { it != model.folder }.take(4).forEach { f ->
                    SuggestionChip({ model.folder = f }, { Text(f.trimEnd('/', '\\').split('/', '\\').last()) })
                }
                AssistChip(
                    { model.browse(model.folder) },
                    { Text(stringResource(Res.string.choose_folder)) },
                    leadingIcon = { Icon(painterResource(Res.drawable.folder), null, Modifier.size(18.dp)) },
                )
            }
            Title(Res.string.level)
            Levels(model)
            if (model.welcome?.screen == true) {
                Row(
                    Modifier.fillMaxWidth().toggleable(model.apps, role = Role.Switch) { model.apps = it }.padding(vertical = 8.dp),
                    Arrangement.spacedBy(16.dp),
                    Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(stringResource(Res.string.apps), style = MaterialTheme.typography.titleMedium)
                        Detail(Res.string.apps_detail)
                    }
                    Switch(model.apps, null)
                }
            }
            Spacer(Modifier.height(8.dp))
        }
        Button(
            model::start,
            Modifier.widthIn(max = 720.dp).fillMaxWidth().padding(16.dp).heightIn(min = 56.dp),
            enabled = draft.ready && model.folder != null,
        ) { Text(stringResource(if (draft.sending != null) Res.string.sending else Res.string.start)) }
    }
    model.browsing?.let { FolderDialog(model, it) }
}

@Composable
private fun Title(text: StringResource) = Text(
    stringResource(text),
    Modifier.padding(top = 12.dp).semantics { heading() },
    style = MaterialTheme.typography.titleMediumEmphasized,
)

@Composable
private fun Detail(text: StringResource) = Text(
    stringResource(text),
    style = MaterialTheme.typography.bodyMedium,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
)

@Composable
private fun Levels(model: Model) {
    val all = listOf(
        Triple(Level.Ask, Res.string.level_ask, Res.string.level_ask_detail),
        Triple(Level.Edits, Res.string.level_edits, Res.string.level_edits_detail),
        Triple(Level.Full, Res.string.level_full, Res.string.level_full_detail),
    )
    Row(Modifier.fillMaxWidth().selectableGroup(), Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween)) {
        all.forEachIndexed { i, (level, name, _) ->
            ToggleButton(
                model.level == level,
                { model.level = level },
                Modifier.weight(1f).heightIn(min = 48.dp).semantics { role = Role.RadioButton },
                shapes = when (i) {
                    0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                    all.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                    else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                },
            ) { Text(stringResource(name), maxLines = 1) }
        }
    }
    val (level, _, detail) = all.first { it.first == model.level }
    Text(
        stringResource(detail),
        style = MaterialTheme.typography.bodyMedium,
        color = if (level == Level.Full) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** Ctrl+Enter sends. Enter alone makes a new line, as it does on a phone. */
@Composable
fun MessageField(
    draft: Draft, label: StringResource, modifier: Modifier,
    lines: Int, hint: String?, send: () -> Unit,
) {
    OutlinedTextField(
        draft.text,
        modifier.onPreviewKeyEvent {
            val go = it.isCtrlPressed && it.key == Key.Enter
            if (go && it.type == KeyEventType.KeyDown && draft.ready) send()
            go
        },
        enabled = draft.sending == null,
        label = { Text(stringResource(label)) },
        placeholder = hint?.let { { Text(it) } },
        shape = MaterialTheme.shapes.extraLarge,
        lineLimits = TextFieldLineLimits.MultiLine(lines, 8),
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences),
    )
}

@Composable
fun rememberAttach(model: Model, draft: Draft): () -> Unit {
    val tooLarge = stringResource(Res.string.too_large, size(model.welcome?.maxFile ?: 0))
    return rememberFilePicker { model.attach(draft, it, tooLarge) }
}

@Composable
private fun Attachments(model: Model, draft: Draft) {
    val pick = rememberAttach(model, draft)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        AssistChip(
            pick,
            { Text(stringResource(if (draft.files.size < MAX_FILES) Res.string.attach else Res.string.too_many)) },
            enabled = draft.files.size < MAX_FILES && model.online && draft.sending == null,
            leadingIcon = { Icon(painterResource(Res.drawable.attach), null, Modifier.size(18.dp)) },
        )
    }
    AttachedFiles(draft)
}

@Composable
fun AttachedFiles(draft: Draft) {
    draft.files.forEach { f ->
        Surface(
            shape = MaterialTheme.shapes.large,
            color = if (f.problem == null) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.errorContainer,
        ) {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
                    Text(f.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(f.problem ?: size(f.size), style = MaterialTheme.typography.bodySmall)
                }
                if (f.id == null && f.problem == null) LoadingIndicator(Modifier.size(32.dp))
                IconButton({ draft.files -= f }, enabled = draft.sending == null) {
                    Icon(painterResource(Res.drawable.close), stringResource(Res.string.detach, f.name))
                }
            }
        }
    }
}

@Composable
private fun FolderDialog(model: Model, at: ToApp.Folder) {
    AlertDialog(
        onDismissRequest = model::stopBrowsing,
        title = { Text(at.path, style = MaterialTheme.typography.titleMedium) },
        text = {
            LazyColumn(Modifier.heightIn(max = 400.dp).fillMaxWidth()) {
                at.parent?.let { up ->
                    item {
                        TextButton({ model.browse(up) }, Modifier.fillMaxWidth()) {
                            Icon(painterResource(Res.drawable.back), null, Modifier.size(20.dp))
                            Text(stringResource(Res.string.up), Modifier.weight(1f).padding(start = 12.dp))
                        }
                    }
                }
                if (at.folders.isEmpty()) item { Text(stringResource(Res.string.no_folders), Modifier.padding(12.dp)) }
                items(at.folders) { name ->
                    TextButton(
                        {
                            val line = if ('\\' in at.path) '\\' else '/'
                            model.browse(at.path.trimEnd(line) + line + name)
                        },
                        Modifier.fillMaxWidth(),
                    ) {
                        Icon(painterResource(Res.drawable.folder), null, Modifier.size(20.dp))
                        Text(name, Modifier.weight(1f).padding(start = 12.dp))
                    }
                }
            }
        },
        confirmButton = {
            Button({ model.folder = at.path; model.stopBrowsing() }) { Text(stringResource(Res.string.choose_this)) }
        },
        dismissButton = { TextButton(model::stopBrowsing) { Text(stringResource(Res.string.cancel)) } },
    )
}

@Composable
fun TrustDialog(model: Model) {
    val t = model.trust ?: return
    AlertDialog(
        onDismissRequest = { model.answerTrust(null) },
        title = { Text(stringResource(Res.string.trust_title)) },
        text = {
            Text(
                stringResource(Res.string.trust_detail, t.found.joinToString("\n")),
                Modifier.verticalScroll(rememberScrollState()),
            )
        },
        confirmButton = { Button({ model.answerTrust(false) }) { Text(stringResource(Res.string.trust_no)) } },
        dismissButton = { TextButton({ model.answerTrust(true) }) { Text(stringResource(Res.string.trust_yes)) } },
    )
}
