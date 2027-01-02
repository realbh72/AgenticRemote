@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.jetbrains.compose.resources.DrawableResource
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.painterResource
import org.jetbrains.compose.resources.stringResource
import remote.agentic.res.*
import kotlin.time.Clock

@Composable
fun App(dark: Boolean, colours: ColorScheme? = null) {
    val scope = rememberCoroutineScope()
    val model = remember { Model(scope) }
    MaterialExpressiveTheme(
        colorScheme = colours ?: if (dark) darkColorScheme() else expressiveLightColorScheme(),
        motionScheme = MotionScheme.expressive(),
    ) {
        Surface(Modifier.fillMaxSize()) {
            if (model.account == null) Connect(model) else Main(model)
        }
    }
}

@Composable
private fun Main(model: Model) {
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(model.problem) {
        model.problem?.let {
            snackbar.showSnackbar(it.detail.ifEmpty { it.code }, withDismissAction = true, duration = SnackbarDuration.Long)
            model.problem = null
        }
    }
    OnBack(model.place != Place.Home) { model.go(Place.Home) }
    Box(Modifier.fillMaxSize().safeDrawingPadding()) {
        Column {
            Banner(model)
            BoxWithConstraints {
                if (maxWidth >= 840.dp) {
                    Row {
                        Tasks(model, Modifier.width(360.dp))
                        VerticalDivider()
                        Detail(model, wide = true, Modifier.weight(1f))
                    }
                } else if (model.place == Place.Home) Tasks(model, Modifier.fillMaxSize())
                else Detail(model, wide = false, Modifier.fillMaxSize())
            }
        }
        Reconnecting(model, Modifier.align(Alignment.TopCenter).padding(horizontal = 64.dp, vertical = 10.dp))
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter))
    }
    TrustDialog(model)
}

/** Problems that stay until something is done on the computer. */
@Composable
private fun Banner(model: Model) {
    val w = model.welcome ?: return
    val text = when {
        w.version != PROTOCOL -> stringResource(Res.string.newer_host)
        w.claude == null -> stringResource(Res.string.no_claude, w.host)
        else -> return
    }
    Notice(text, Modifier.fillMaxWidth(), RectangleShape)
}

/**
 * Comes and goes at any moment, so it lies over the title instead of moving the
 * page: a tap must never land on a different button from the one aimed at.
 */
@Composable
private fun Reconnecting(model: Model, modifier: Modifier) {
    // A moment without a connection is normal, for example when a phone wakes.
    val shown by produceState(false, model.online) {
        value = false
        if (!model.online) { delay(1500); value = true }
    }
    if (shown) Notice(stringResource(Res.string.reconnecting), modifier, CircleShape)
}

@Composable
private fun Notice(text: String, modifier: Modifier, shape: Shape) = Surface(
    modifier.semantics { liveRegion = LiveRegionMode.Polite },
    shape,
    MaterialTheme.colorScheme.tertiaryContainer,
) {
    Text(text, Modifier.padding(horizontal = 16.dp, vertical = 12.dp), style = MaterialTheme.typography.bodyMedium)
}

@Composable
private fun Detail(model: Model, wide: Boolean, modifier: Modifier) {
    when (val p = model.place) {
        Place.Home -> Box(modifier.fillMaxHeight(), Alignment.Center) {
            Text(stringResource(Res.string.pick_task), color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Place.New -> NewTask(model, wide, modifier)
        Place.Settings -> Settings(model, wide, modifier)
        is Place.Task -> key(p.id) { model.sessions[p.id]?.let { Task(model, it, wide, modifier) } }
    }
}

@Composable
private fun Tasks(model: Model, modifier: Modifier) {
    val all = model.sessions.values.sortedByDescending { it.updated }
    Scaffold(
        modifier,
        containerColor = Color.Transparent,
        contentWindowInsets = WindowInsets(0),
        topBar = {
            TopBar(stringResource(Res.string.tasks), null) {
                Symbol(Res.drawable.devices, Res.string.settings) { model.go(Place.Settings) }
            }
        },
        floatingActionButton = {
            MediumExtendedFloatingActionButton(
                onClick = { model.go(Place.New) },
                // Its text is hidden from screen readers, so the icon carries the name.
                icon = { Icon(painterResource(Res.drawable.add), stringResource(Res.string.new_task)) },
                text = { Text(stringResource(Res.string.new_task)) },
            )
        },
    ) { inside ->
        if (all.isEmpty() && model.online) {
            Column(
                Modifier.fillMaxSize().padding(32.dp),
                Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
                Alignment.CenterHorizontally,
            ) {
                Mark(72.dp)
                Text(stringResource(Res.string.no_tasks), style = MaterialTheme.typography.headlineSmallEmphasized)
                Text(
                    stringResource(Res.string.no_tasks_detail, model.welcome?.host.orEmpty()),
                    textAlign = TextAlign.Center,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            // An empty list on top would hide this from screen readers.
            return@Scaffold
        }
        LazyColumn(
            Modifier.padding(inside).fillMaxSize(),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 112.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            items(all, { it.id }) { s ->
                val chosen = model.place == Place.Task(s.id)
                val colours = MaterialTheme.colorScheme
                Row(
                    Modifier.animateItem().fillMaxWidth().clip(MaterialTheme.shapes.large)
                        .background(
                            when {
                                chosen -> colours.secondaryContainer
                                s.state == State.Waiting -> colours.primaryContainer
                                else -> colours.surfaceContainerLow
                            },
                        )
                        .clickable { model.go(Place.Task(s.id)) }.padding(16.dp),
                    Arrangement.spacedBy(16.dp),
                    Alignment.CenterVertically,
                ) {
                    StateMark(s.state, 32.dp)
                    Column(Modifier.weight(1f)) {
                        Text(s.title, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Text(
                            "${stringResource(s.state.label)} · ${ago(s.updated)}",
                            style = MaterialTheme.typography.bodyMedium,
                            color = colours.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }
}

// Shared pieces.

@Composable
fun TopBar(title: String, back: (() -> Unit)?, actions: @Composable RowScope.() -> Unit = {}) {
    TopAppBar(
        title = { Text(title, Modifier.semantics { heading() }, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = { if (back != null) Symbol(Res.drawable.back, Res.string.back, onClick = back) },
        actions = actions,
        windowInsets = WindowInsets(0),
        colors = TopAppBarDefaults.topAppBarColors(containerColor = Color.Transparent),
    )
}

@Composable
fun Symbol(icon: DrawableResource, label: StringResource, enabled: Boolean = true, onClick: () -> Unit) {
    IconButton(onClick, enabled = enabled) { Icon(painterResource(icon), stringResource(label)) }
}

@Composable
fun Mark(size: Dp, colour: Color = MaterialTheme.colorScheme.primary) {
    Box(Modifier.size(size).clip(MaterialShapes.Cookie9Sided.toShape()).background(colour))
}

val State.label
    get() = when (this) {
        State.Working -> Res.string.working
        State.Waiting -> Res.string.waiting
        State.Done -> Res.string.done
        State.Failed -> Res.string.failed
        State.Stopped -> Res.string.stopped
    }

/** Each state has its own shape, so it does not depend on seeing colour. Always shown beside its name. */
@Composable
fun StateMark(state: State, size: Dp) {
    val colours = MaterialTheme.colorScheme
    Box(Modifier.size(size).clearAndSetSemantics {}) {
        val (shape, colour) = when (state) {
            State.Working -> return@Box LoadingIndicator(Modifier.fillMaxSize())
            State.Waiting -> MaterialShapes.Cookie9Sided to colours.primary
            State.Done -> MaterialShapes.Circle to colours.tertiary
            State.Failed -> MaterialShapes.Burst to colours.error
            State.Stopped -> MaterialShapes.Square to colours.outline
        }
        Box(Modifier.fillMaxSize().padding(3.dp).clip(shape.toShape()).background(colour))
    }
}

@Composable
fun ago(time: Long): String {
    val now by produceState(Clock.System.now().toEpochMilliseconds()) {
        while (true) {
            delay(15_000)
            value = Clock.System.now().toEpochMilliseconds()
        }
    }
    val minutes = ((now - time) / 60_000).toInt()
    return when {
        minutes < 1 -> stringResource(Res.string.now)
        minutes < 60 -> stringResource(Res.string.minutes, minutes)
        minutes < 48 * 60 -> stringResource(Res.string.hours, minutes / 60)
        else -> stringResource(Res.string.days, minutes / 1440)
    }
}

fun size(bytes: Long): String = when {
    bytes < 1000 -> "$bytes B"
    bytes < 1_000_000 -> "${bytes / 1000} KB"
    else -> "${bytes / 1_000_000} MB"
}
