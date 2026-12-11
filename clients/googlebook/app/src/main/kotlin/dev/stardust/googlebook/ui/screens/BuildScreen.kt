package dev.stardust.googlebook.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BuildScreen() {
    var profile by rememberSaveable { mutableStateOf("performance") }
    val profiles = listOf("performance" to "Производительность", "quality" to "Качество")

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text("Сборка", style = MaterialTheme.typography.headlineLarge)
        Text(
            "Профили взаимоисключающие: выбран ровно один.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
            profiles.forEachIndexed { index, (key, label) ->
                SegmentedButton(
                    selected = profile == key,
                    onClick = { profile = key },
                    shape = SegmentedButtonDefaults.itemShape(index = index, count = profiles.size),
                ) {
                    Text(label)
                }
            }
        }

        listOf("Sodium", "Distant Horizons", "Iris", "Voxy").forEach { name ->
            ListItem(
                headlineContent = { Text(name) },
                supportingContent = { Text("опциональный мод") },
                trailingContent = {
                    Switch(checked = name != "Voxy", onCheckedChange = {})
                },
            )
            HorizontalDivider()
        }
    }
}
