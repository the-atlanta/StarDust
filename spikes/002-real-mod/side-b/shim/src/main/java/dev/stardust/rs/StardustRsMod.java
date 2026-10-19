package dev.stardust.rs;

import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.ModContainer;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.loading.FMLPaths;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.ServerChatEvent;
import net.neoforged.neoforge.event.entity.player.PlayerEvent;
import net.neoforged.neoforge.event.server.ServerStartedEvent;
import net.neoforged.neoforge.event.tick.ServerTickEvent;
import net.minecraft.ChatFormatting;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.MutableComponent;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerPlayer;
import org.rustlang.runtime.Utf8View;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.stream.Collectors;

/**
 * Сторона B: серверный сабсет StarDust с Rust-ядром (rustc_codegen_jvm).
 *
 * <p>Шим — только точки входа и JVM-API (события NeoForge, компоненты чата).
 * Вся логика (конфиг, подсчёт mspt/tps, JSON, HTTP POST) — в Rust-ядре
 * ({@code stardust_core}), вызывается через org.rustlang.runtime.symbols.*.
 *
 * <p>Миксинов нет: join/quit/chat/тик покрываются шиной событий NeoForge.
 * (Находка про миксины — в README спайка.)
 */
@Mod(StardustRsMod.MOD_ID)
public final class StardustRsMod {
    public static final String MOD_ID = "stardust_rs";
    public static final Logger LOGGER = LoggerFactory.getLogger("StardustRs");

    public StardustRsMod(IEventBus modEventBus, ModContainer modContainer) {
        LOGGER.info("Stardust-rs shim initialized");
        NeoForge.EVENT_BUS.addListener(this::onServerStarted);
        NeoForge.EVENT_BUS.addListener(this::onPlayerLoggedIn);
        NeoForge.EVENT_BUS.addListener(this::onPlayerLoggedOut);
        NeoForge.EVENT_BUS.addListener(this::onServerChat);
        NeoForge.EVENT_BUS.addListener(this::onServerTick);
    }

    private void onServerStarted(ServerStartedEvent event) {
        int rc = org.rustlang.runtime.symbols.stardust_init
                .stardust_init(Utf8View.fromJavaString(FMLPaths.CONFIGDIR.get().toString()));
        LOGGER.info("Stardust-rs core init rc={}", rc);
    }

    private void onPlayerLoggedIn(PlayerEvent.PlayerLoggedInEvent event) {
        if (event.getEntity() instanceof ServerPlayer player) {
            broadcastJoinLeave(player, "+", ChatFormatting.GREEN);
            org.rustlang.runtime.symbols.stardust_on_player_join.stardust_on_player_join(
                    Utf8View.fromJavaString(player.getGameProfile().getName()),
                    Utf8View.fromJavaString(player.getGameProfile().getId().toString()));
        }
    }

    private void onPlayerLoggedOut(PlayerEvent.PlayerLoggedOutEvent event) {
        if (event.getEntity() instanceof ServerPlayer player) {
            broadcastJoinLeave(player, "-", ChatFormatting.RED);
            org.rustlang.runtime.symbols.stardust_on_player_quit.stardust_on_player_quit(
                    Utf8View.fromJavaString(player.getGameProfile().getName()),
                    Utf8View.fromJavaString(player.getGameProfile().getId().toString()));
        }
    }

    private void onServerChat(ServerChatEvent event) {
        // Как сторона A: отменяем ванильную раздачу и шлём своё "[name] text".
        event.setCanceled(true);
        ServerPlayer player = event.getPlayer();

        org.rustlang.runtime.symbols.stardust_on_chat.stardust_on_chat(
                Utf8View.fromJavaString(player.getGameProfile().getName()),
                Utf8View.fromJavaString(event.getRawText()));

        MutableComponent chatMessage = Component.empty()
                .append(Component.literal("[").withStyle(ChatFormatting.GRAY))
                .append(Component.literal(player.getGameProfile().getName()))
                .append(Component.literal("] ").withStyle(ChatFormatting.GRAY))
                .append(Component.literal(event.getRawText()));
        MinecraftServer server = player.getServer();
        if (server != null) {
            server.getPlayerList().broadcastSystemMessage(chatMessage, false);
        }
    }

    private void onServerTick(ServerTickEvent.Post event) {
        MinecraftServer server = event.getServer();
        if (server == null || !server.isDedicatedServer()) return;

        long tick = server.getTickCount();
        // Список игроков собираем только на границе телеметрии (как A),
        // чтобы не добавлять шиму работу на каждом тике.
        String playersCsv = tick % 300 == 0
                ? server.getPlayerList().getPlayers().stream()
                        .map(p -> p.getGameProfile().getName())
                        .collect(Collectors.joining(","))
                : "";
        org.rustlang.runtime.symbols.stardust_on_tick.stardust_on_tick(
                tick, System.nanoTime(), Utf8View.fromJavaString(playersCsv));
    }

    private static void broadcastJoinLeave(ServerPlayer player, String sign, ChatFormatting color) {
        MinecraftServer server = player.getServer();
        if (server == null) return;
        MutableComponent message = Component.empty()
                .append(Component.literal("[").withStyle(ChatFormatting.GRAY))
                .append(Component.literal(sign).withStyle(color))
                .append(Component.literal("] ").withStyle(ChatFormatting.GRAY))
                .append(Component.literal(player.getGameProfile().getName()));
        for (ServerPlayer p : server.getPlayerList().getPlayers()) {
            p.sendSystemMessage(message);
        }
    }
}
