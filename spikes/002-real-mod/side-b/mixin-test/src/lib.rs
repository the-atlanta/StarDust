#![feature(register_tool)]
#![register_tool(jvm_codegen)]

// Класс-уровень: @Mixin(PlayerList.class) — макрос это умеет (проверяем).
#[jvm::annotation("org.spongepowered.asm.mixin.Mixin",
    r#type = class("net.minecraft.server.players.PlayerList"))]
pub struct PlayerListMixin {
    pub unused: i32,
}
