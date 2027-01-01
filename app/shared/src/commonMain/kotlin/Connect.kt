@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.getString
import org.jetbrains.compose.resources.stringResource
import remote.agentic.res.*

@Composable
fun Connect(model: Model) {
    // The web app always talks to the computer it came from.
    val page = remember { takePageAddress()?.let(::target) }
    val address = rememberTextFieldState()
    val code = rememberTextFieldState(page?.code.orEmpty())
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }

    fun connect() {
        if (busy) return
        busy = true
        problem = null
        scope.launch {
            val to = page ?: target(address.text.toString())
            try {
                if (to == null) problem = getString(Res.string.bad_address)
                // A pasted link brings its own code. The page's is already in the box.
                else model.pair(to.url, to.code.takeIf { page == null } ?: code.text.toString())
            } catch (e: CancellationException) {
                throw e
            } catch (e: HostException) {
                problem = if (e.code == "wrong_code") getString(Res.string.wrong_code) else e.message
            } catch (_: Throwable) {
                problem = getString(Res.string.unreachable, to?.url.orEmpty())
            }
            busy = false
        }
    }
    LaunchedEffect(Unit) { if (page?.code != null) connect() }

    Column(
        Modifier.fillMaxSize().safeDrawingPadding().verticalScroll(rememberScrollState()).padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(Modifier.widthIn(max = 480.dp).fillMaxWidth(), Arrangement.spacedBy(20.dp)) {
            Spacer(Modifier.height(24.dp))
            Mark(72.dp)
            Text(
                stringResource(Res.string.connect_title),
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.headlineMediumEmphasized,
            )
            Text(stringResource(Res.string.connect_intro), style = MaterialTheme.typography.bodyLarge)
            if (page == null) {
                OutlinedTextField(
                    address, Modifier.fillMaxWidth(),
                    label = { Text(stringResource(Res.string.address)) },
                    supportingText = { Text(stringResource(Res.string.address_help)) },
                    lineLimits = TextFieldLineLimits.SingleLine,
                    keyboardOptions = KeyboardOptions(
                        KeyboardCapitalization.None, autoCorrectEnabled = false, KeyboardType.Uri, ImeAction.Next,
                    ),
                )
            }
            // The link already holds the code.
            if ("#pair=" !in address.text) {
                OutlinedTextField(
                    code, Modifier.fillMaxWidth(),
                    label = { Text(stringResource(Res.string.code)) },
                    supportingText = { Text(stringResource(Res.string.code_help)) },
                    lineLimits = TextFieldLineLimits.SingleLine,
                    keyboardOptions = KeyboardOptions(
                        KeyboardCapitalization.Characters, autoCorrectEnabled = false, KeyboardType.Ascii, ImeAction.Go,
                    ),
                    onKeyboardAction = { connect() },
                )
            }
            val shown = problem ?: model.problem?.takeIf { it.code == "not_paired" }?.let { stringResource(Res.string.not_paired) }
            if (shown != null) {
                Text(shown, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, color = MaterialTheme.colorScheme.error)
            }
            Button(
                ::connect,
                Modifier.fillMaxWidth().heightIn(min = 56.dp),
                enabled = !busy && (code.text.isNotBlank() || "#pair=" in address.text),
            ) { Text(stringResource(if (busy) Res.string.connecting else Res.string.connect)) }
        }
    }
}
