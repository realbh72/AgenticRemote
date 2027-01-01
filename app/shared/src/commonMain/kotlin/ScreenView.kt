@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

import androidx.compose.foundation.Image
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.decodeToImageBitmap
import org.jetbrains.compose.resources.stringResource
import remote.agentic.res.*
import kotlin.io.encoding.Base64

/** The computer's screen, what is on it in words and, if asked, Claude's description. */
@Composable
fun ScreenView(model: Model, busy: Boolean, modifier: Modifier) {
    var shown by remember { mutableStateOf<HostScreen?>(null) }
    var summary by remember { mutableStateOf<String?>(null) }
    var describing by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    suspend fun look(describe: Boolean) {
        try {
            val s = model.screen(describe)
            shown = s
            if (describe) summary = s.summary
            problem = null
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            problem = e.message ?: "$e"
        }
    }
    LaunchedEffect(busy) {
        do {
            if (!describing) look(false)
            delay(4000)
        } while (busy)
    }
    Column(modifier.verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(12.dp)) {
        problem?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        val s = shown
        if (s == null) {
            if (problem == null) LoadingIndicator(Modifier.align(Alignment.CenterHorizontally))
            return@Column
        }
        Picture(s)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(Res.string.captured, ago(s.time)),
                Modifier.weight(1f),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            TextButton({ scope.launch { look(false) } }) { Text(stringResource(Res.string.refresh)) }
            FilledTonalButton({
                describing = true
                scope.launch {
                    look(true)
                    describing = false
                }
            }, enabled = !describing && model.welcome?.claude != null) {
                Text(stringResource(if (describing) Res.string.summarising else Res.string.summarise))
            }
        }
        summary?.let {
            Text(
                styled(it, MaterialTheme.colorScheme),
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        val front = s.windows.find { it.active }?.title
        Text(
            if (front == null) stringResource(Res.string.nothing_front) else stringResource(Res.string.in_front, front),
            style = MaterialTheme.typography.titleMediumEmphasized,
        )
        s.windows.asReversed().filter { it.title.isNotBlank() }.forEach { w ->
            val names = w.items.map { it.name }.filter { it.isNotBlank() }.distinct()
            Text(
                if (w.accessible) "${w.title}: ${names.joinToString()}" else stringResource(Res.string.hidden_controls, w.title),
                style = MaterialTheme.typography.bodyMedium,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun Picture(s: HostScreen) {
    val image = remember(s.time) { Base64.decode(s.picture).decodeToImageBitmap() }
    BoxWithConstraints(Modifier.fillMaxWidth().aspectRatio(s.width.toFloat() / s.height).clip(MaterialTheme.shapes.medium)) {
        val scale = maxWidth / s.width
        Image(image, stringResource(Res.string.screen_picture), Modifier.fillMaxSize())
        s.windows.find { it.active }?.rect?.let { r ->
            Box(
                Modifier.offset(scale * r.x - 3.dp, scale * r.y - 3.dp).size(scale * r.w + 6.dp, scale * r.h + 6.dp)
                    .border(3.dp, MaterialTheme.colorScheme.primary, MaterialTheme.shapes.extraSmall),
            )
        }
    }
}
