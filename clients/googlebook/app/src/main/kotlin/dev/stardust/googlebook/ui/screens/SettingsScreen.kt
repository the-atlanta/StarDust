package dev.stardust.googlebook.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun SettingsScreen() {
    var dynamicColor by rememberSaveable { mutableStateOf(true) }
    var animations by rememberSaveable { mutableStateOf(true) }
    var oldDesign by rememberSaveable { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(vertical = 24.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(
            "Настройки",
            modifier = Modifier.padding(horizontal = 24.dp),
            style = MaterialTheme.typography.headlineLarge,
        )

        Text(
            "Интерфейс",
            modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
            style = MaterialTheme.typography.titleSmall,
            color = MaterialTheme.colorScheme.primary,
        )
        ListItem(
            headlineContent = { Text("Динамический цвет") },
            supportingContent = { Text("Цвета из обоев системы") },
            trailingContent = { Switch(checked = dynamicColor, onCheckedChange = { dynamicColor = it }) },
        )
        ListItem(
            headlineContent = { Text("Анимации") },
            trailingContent = { Switch(checked = animations, onCheckedChange = { animations = it }) },
        )
        ListItem(
            headlineContent = { Text("Вернуться к старому дизайну") },
            supportingContent = { Text("Классический UI лаунчера") },
            trailingContent = { Switch(checked = oldDesign, onCheckedChange = { oldDesign = it }) },
        )

        HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

        Text(
            "Ядро",
            modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
            style = MaterialTheme.typography.titleSmall,
            color = MaterialTheme.colorScheme.primary,
        )
        ListItem(
            headlineContent = { Text("Адрес gRPC") },
            supportingContent = { Text("127.0.0.1:47627") },
        )
        ListItem(
            headlineContent = { Text("О приложении") },
            supportingContent = { Text("Stardust 0.1.0 · Googlebook") },
        )
    }
}
