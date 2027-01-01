@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import org.jetbrains.compose.resources.painterResource
import org.jetbrains.compose.resources.stringResource
import remote.agentic.res.*

@Composable
fun Settings(model: Model, wide: Boolean, modifier: Modifier) {
    Column(modifier.fillMaxHeight()) {
        TopBar(stringResource(Res.string.settings), { model.go(Place.Home) }.takeIf { !wide })
        Column(
            Modifier.verticalScroll(rememberScrollState()).widthIn(max = 720.dp).padding(16.dp),
            Arrangement.spacedBy(8.dp),
        ) {
            Text(
                model.account?.host.orEmpty(),
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.headlineSmallEmphasized,
            )
            Text(model.account?.url.orEmpty())
            model.welcome?.claude?.let { Text("${stringResource(Res.string.claude_version)}: $it") }
            Text(
                stringResource(Res.string.paired_devices),
                Modifier.padding(top = 24.dp).semantics { heading() },
                style = MaterialTheme.typography.titleMediumEmphasized,
            )
            val me = model.welcome?.device
            model.devices.orEmpty().forEach { d ->
                Row(Modifier.fillMaxWidth().heightIn(min = 56.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(d.name, style = MaterialTheme.typography.bodyLarge)
                        Text(
                            if (d.id == me) stringResource(Res.string.this_device) else stringResource(Res.string.last_used, ago(d.seen)),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (d.id != me) {
                        IconButton({ model.revoke(d.id) }, enabled = model.online) {
                            Icon(painterResource(Res.drawable.close), stringResource(Res.string.unpair, d.name))
                        }
                    }
                }
            }
            Text(stringResource(Res.string.add_device), color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(16.dp))
            OutlinedButton({ model.leave(tellHost = true) }, Modifier.heightIn(min = 48.dp)) { Text(stringResource(Res.string.leave)) }
            Text(
                stringResource(Res.string.leave_detail),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
