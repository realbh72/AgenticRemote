@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource
import remote.agentic.res.*

@Composable
fun RequestCard(model: Model, s: Session, r: Request) = Card(
    Modifier.fillMaxWidth().widthIn(max = 720.dp).semantics { liveRegion = LiveRegionMode.Polite },
    shape = MaterialTheme.shapes.extraLarge,
    colors = CardDefaults.cardColors(MaterialTheme.colorScheme.primaryContainer),
) {
    Column(Modifier.padding(20.dp), Arrangement.spacedBy(12.dp)) {
        val waiting = r.id in model.answering
        when (r) {
            is Request.Approval -> Approval(r, !waiting) { model.answer(s.id, r.id, it) }
            is Request.Questions -> Questions(r, !waiting) { decision, answers -> model.answer(s.id, r.id, decision, answers) }
        }
    }
}

@Composable
private fun Approval(r: Request.Approval, enabled: Boolean, answer: (Decision) -> Unit) {
    Column {
        Text(stringResource(Res.string.claude_wants), style = MaterialTheme.typography.labelLarge)
        Text(toolName(r.tool), Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLargeEmphasized)
    }
    // Everything that will happen, never shortened here: this is what is being approved.
    if (r.detail.isNotBlank()) Text(r.detail, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodyMedium)
    r.app?.let { Text(stringResource(Res.string.in_app, it), style = MaterialTheme.typography.bodyLargeEmphasized) }
    if (r.preview.isNotBlank()) Code(r.preview)
    if (r.why.isNotBlank() && r.why != r.detail && r.app == null) Text(r.why, style = MaterialTheme.typography.bodyMedium)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Quiet(Res.string.deny, enabled, Modifier.weight(1f)) { answer(Decision.Deny) }
        Button({ answer(Decision.Once) }, Modifier.weight(1f).heightIn(min = 56.dp), enabled) {
            Text(stringResource(Res.string.allow_once))
        }
    }
    val more = r.app?.let { stringResource(Res.string.allow_app, it) }
        ?: r.rules?.let { stringResource(Res.string.allow_rule, it.joinToString(", ")) }
    if (more != null) {
        TextButton(
            { answer(Decision.Session) },
            Modifier.fillMaxWidth().heightIn(min = 48.dp),
            enabled,
            // The usual colour can be hard to read on this card with a wallpaper's colours.
            colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onPrimaryContainer),
        ) { Text(more) }
    }
}

@Composable
private fun Quiet(text: StringResource, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) =
    Button(
        onClick, modifier.heightIn(min = 56.dp), enabled,
        colors = ButtonDefaults.buttonColors(MaterialTheme.colorScheme.surface, MaterialTheme.colorScheme.onSurface),
    ) { Text(stringResource(text)) }

@Composable
private fun Questions(r: Request.Questions, enabled: Boolean, answer: (Decision, Map<String, String>) -> Unit) {
    val answers = remember { mutableStateMapOf<String, String>() }
    r.questions.forEach { q -> key(q.question) { Question(q) { if (it == null) answers.remove(q.question) else answers[q.question] = it } } }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Quiet(Res.string.skip, enabled, Modifier.weight(1f)) { answer(Decision.Deny, emptyMap()) }
        Button(
            { answer(Decision.Once, answers.toMap()) },
            Modifier.weight(1f).heightIn(min = 56.dp),
            enabled && answers.size == r.questions.size,
        ) { Text(stringResource(Res.string.answer)) }
    }
}

@Composable
private fun Question(q: Question, change: (String?) -> Unit) {
    val chosen = remember { mutableStateListOf<String>() }
    val other = rememberTextFieldState()
    val now by rememberUpdatedState(change)
    LaunchedEffect(Unit) {
        snapshotFlow { chosen.toList() to other.text.trim().toString() }.collect { (picked, typed) ->
            // Without several choices, what was typed is the answer.
            val all = if (q.multiSelect || typed.isEmpty()) picked + typed else listOf(typed)
            now(all.filter { it.isNotEmpty() }.joinToString(", ").ifEmpty { null })
        }
    }
    Column {
        Text(q.question, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMediumEmphasized)
        q.options.forEach { o ->
            val on = o.label in chosen && (q.multiSelect || other.text.isBlank())
            val choose = if (q.multiSelect) {
                Modifier.toggleable(on, role = Role.Checkbox) { if (it) chosen += o.label else chosen -= o.label }
            } else {
                Modifier.selectable(on, role = Role.RadioButton) {
                    chosen.clear()
                    chosen += o.label
                    other.clearText()
                }
            }
            Row(
                Modifier.fillMaxWidth().then(choose).heightIn(min = 48.dp).padding(vertical = 4.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                if (q.multiSelect) Checkbox(on, null) else RadioButton(on, null)
                Column {
                    Text(o.label, style = MaterialTheme.typography.bodyLarge)
                    if (o.description.isNotBlank()) Text(o.description, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
        OutlinedTextField(other, Modifier.fillMaxWidth(), label = { Text(stringResource(Res.string.other)) })
    }
}
