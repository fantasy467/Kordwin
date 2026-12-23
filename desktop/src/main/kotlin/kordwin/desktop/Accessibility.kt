@file:OptIn(ExperimentalMaterial3Api::class)

package kordwin.desktop

import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics

/** Official Material 3 PlainTooltip wrapper for icon-only controls. */
@Composable
fun AppTooltip(label: String, content: @Composable () -> Unit) {
    val state = rememberTooltipState()
    TooltipBox(
        positionProvider = TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = {
            PlainTooltip {
                Text(label, fontFamily = FontStore.mixed(400))
            }
        },
        state = state,
    ) {
        content()
    }
}

fun Modifier.accessibleLabel(label: String): Modifier =
    this.semantics { contentDescription = label }
