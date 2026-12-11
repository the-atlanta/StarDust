package dev.stardust.googlebook.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.Inventory2
import androidx.compose.material.icons.outlined.Newspaper
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteScaffold
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.vector.ImageVector
import dev.stardust.googlebook.ui.screens.BuildScreen
import dev.stardust.googlebook.ui.screens.HomeScreen
import dev.stardust.googlebook.ui.screens.NewsScreen
import dev.stardust.googlebook.ui.screens.ServerScreen
import dev.stardust.googlebook.ui.screens.SettingsScreen

enum class Destination(val label: String, val icon: ImageVector) {
    Home("Главная", Icons.Outlined.Home),
    Build("Сборка", Icons.Outlined.Inventory2),
    Server("Сервер", Icons.Outlined.Dns),
    News("Новости", Icons.Outlined.Newspaper),
    Settings("Настройки", Icons.Outlined.Settings),
}

/**
 * Единая оболочка клиента: навигация сама выбирает bottom bar / rail / drawer
 * в зависимости от ширины окна (NavigationSuiteScaffold).
 */
@Composable
fun StardustApp() {
    var destination by rememberSaveable { mutableStateOf(Destination.Home) }

    NavigationSuiteScaffold(
        navigationSuiteItems = {
            Destination.entries.forEach { item ->
                item(
                    selected = item == destination,
                    onClick = { destination = item },
                    icon = { Icon(item.icon, contentDescription = item.label) },
                    label = { Text(item.label) },
                )
            }
        },
    ) {
        when (destination) {
            Destination.Home -> HomeScreen()
            Destination.Build -> BuildScreen()
            Destination.Server -> ServerScreen()
            Destination.News -> NewsScreen()
            Destination.Settings -> SettingsScreen()
        }
    }
}
