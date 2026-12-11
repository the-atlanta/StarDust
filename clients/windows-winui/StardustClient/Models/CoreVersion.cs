namespace Stardust.Client;

/// <summary>Версия ядра и версия контракта (proto <c>stardust.core.v1.VersionInfo</c>).</summary>
public sealed record CoreVersion(string Core, string Protocol);
