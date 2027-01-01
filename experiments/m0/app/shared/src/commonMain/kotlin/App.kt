@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.jetbrains.compose.resources.painterResource
import org.jetbrains.compose.resources.stringResource
import remote.agentic.m0.res.*

private enum class Status { Waiting, Working, Stopped }

@Composable
fun App(dark: Boolean, colours: ColorScheme? = null) {
    val map by produceState<ScreenMap?>(null) {
        value = parseScreenMap(Res.readBytes("files/map.json").decodeToString())
    }
    MaterialExpressiveTheme(
        colorScheme = colours ?: if (dark) darkColorScheme() else expressiveLightColorScheme(),
        motionScheme = MotionScheme.expressive(),
    ) {
        Surface(Modifier.fillMaxSize()) { map?.let { Session(it) } }
    }
}

@Composable
private fun Session(map: ScreenMap) {
    var status by remember { mutableStateOf(Status.Waiting) }
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
        val wide = maxWidth >= 840.dp
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 104.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Header(status)
            if (wide) {
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    ScreenCard(map, Modifier.weight(1.3f))
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                        Activity(status) { status = it }
                    }
                }
            } else {
                Activity(status) { status = it }
                ScreenCard(map, Modifier.fillMaxWidth())
            }
        }
        HorizontalFloatingToolbar(
            expanded = true,
            modifier = Modifier.align(Alignment.BottomCenter).padding(16.dp),
        ) {
            TextButton(onClick = {}) { Text(stringResource(Res.string.summarise)) }
            Spacer(Modifier.width(8.dp))
            Button(
                onClick = { status = Status.Stopped },
                colors = ButtonDefaults.buttonColors(MaterialTheme.colorScheme.error, MaterialTheme.colorScheme.onError),
            ) { Text(stringResource(Res.string.stop)) }
        }
    }
}

@Composable
private fun Header(status: Status) {
    val label = when (status) {
        Status.Waiting -> Res.string.waiting
        Status.Working -> Res.string.working
        Status.Stopped -> Res.string.stopped
    }
    val shape = when (status) {
        Status.Waiting -> MaterialShapes.Cookie9Sided
        Status.Working -> MaterialShapes.SoftBurst
        Status.Stopped -> MaterialShapes.Square
    }.toShape()
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Box(Modifier.size(48.dp).clip(shape).background(MaterialTheme.colorScheme.primary))
        Column {
            Text(
                stringResource(label),
                style = MaterialTheme.typography.labelLargeEmphasized,
                color = MaterialTheme.colorScheme.primary,
            )
            Text(
                stringResource(Res.string.goal),
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.headlineSmallEmphasized,
            )
        }
    }
}

@Composable
private fun Activity(status: Status, set: (Status) -> Unit) {
    if (status == Status.Working) LinearWavyProgressIndicator(Modifier.fillMaxWidth())
    if (status == Status.Waiting) {
        Card(
            Modifier.fillMaxWidth(),
            shape = MaterialTheme.shapes.extraLarge,
            colors = CardDefaults.cardColors(MaterialTheme.colorScheme.primaryContainer),
        ) {
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(stringResource(Res.string.approval_title), style = MaterialTheme.typography.titleLargeEmphasized)
                Text(stringResource(Res.string.approval_why))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = { set(Status.Stopped) },
                        modifier = Modifier.weight(1f).heightIn(min = 56.dp),
                        colors = ButtonDefaults.buttonColors(
                            MaterialTheme.colorScheme.surface, MaterialTheme.colorScheme.onSurface,
                        ),
                    ) {
                        Text(stringResource(Res.string.deny))
                    }
                    Button(onClick = { set(Status.Working) }, Modifier.weight(1f).heightIn(min = 56.dp)) {
                        Text(stringResource(Res.string.allow_once))
                    }
                }
                TextButton(onClick = { set(Status.Working) }, Modifier.fillMaxWidth()) {
                    Text(stringResource(Res.string.allow_session))
                }
            }
        }
    }
    OutlinedTextField(
        rememberTextFieldState(), Modifier.fillMaxWidth(),
        label = { Text(stringResource(Res.string.ask)) },
    )
}

@Composable
private fun ScreenCard(map: ScreenMap, modifier: Modifier) {
    Card(modifier, shape = MaterialTheme.shapes.extraLarge) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(
                stringResource(Res.string.on_screen),
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.titleMediumEmphasized,
            )
            val front = map.windows.find { it.active }?.title.orEmpty()
            val inFront = stringResource(Res.string.in_front, front)
            BoxWithConstraints(
                Modifier.fillMaxWidth().aspectRatio(map.width.toFloat() / map.height)
                    .clip(MaterialTheme.shapes.large).semantics { contentDescription = inFront },
            ) {
                val scale = maxWidth / map.width
                Image(painterResource(Res.drawable.screen), null, Modifier.fillMaxSize())
                map.windows.forEach { w ->
                    val colour = if (w.active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline
                    // Drawn outside the window so the outline never covers its text.
                    val line = if (w.active) 3.dp else 1.dp
                    Box(
                        Modifier.offset(scale * w.rect.x - line, scale * w.rect.y - line)
                            .size(scale * w.rect.w + line * 2, scale * w.rect.h + line * 2)
                            .border(line, colour, MaterialTheme.shapes.extraSmall),
                    )
                }
            }
            Text(inFront, style = MaterialTheme.typography.bodyLargeEmphasized)
            map.windows.asReversed().forEach { w ->
                Text(
                    if (w.accessible) "${w.title}: ${w.items.joinToString { it.name }}"
                    else stringResource(Res.string.no_detail, w.title),
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                stringResource(Res.string.captured),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
