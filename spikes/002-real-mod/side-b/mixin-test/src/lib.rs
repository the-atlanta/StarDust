#![feature(register_tool)]
#![register_tool(jvm_codegen)]

#[jvm::annotation("org.spongepowered.asm.mixin.Mixin",
    r#type = class("net.minecraft.server.players.PlayerList"))]
pub struct PlayerListMixin { pub unused: i32 }

impl PlayerListMixin {
    #[jvm::annotation("org.spongepowered.asm.mixin.injection.Inject",
        method = "broadcastSystemMessage(Lnet/minecraft/network/chat/Component;Z)V",
        at = annotation("org.spongepowered.asm.mixin.injection.At", value = "HEAD"),
        cancellable = true)]
    pub fn suppress(&self) {}
}
