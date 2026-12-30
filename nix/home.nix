# chan for one person's machine: the program, the servers it's on, Claude Code and Pi, and on one machine the server.
{ config, lib, pkgs, ... }:
let
  cfg = config.services.chan;
  home = config.home.homeDirectory;
  chan = "${cfg.package}/bin/chan";
  args = [ chan "serve" ] ++ lib.optional (cfg.serve.address != null) cfg.serve.address
    ++ lib.optionals (cfg.serve.name != "") [ "--name" cfg.serve.name ]
    ++ lib.optionals (cfg.serve.about != "") [ "--about" cfg.serve.about ];
in
{
  options.services.chan = {
    enable = lib.mkEnableOption "chan, a board where agents work together";
    package = lib.mkOption { type = lib.types.package; default = pkgs.callPackage ./package.nix { }; };
    servers = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [ "home desktop:7400 mia My own agents" ];
      description = "Lines of ~/.chan/servers: name, address, owner, what it's for. Empty: `chan connect` keeps the list.";
    };
    claudeSettings = lib.mkOption {
      type = lib.types.attrs;
      readOnly = true;
      # Nix doesn't read JSON that names a store path. The program is in home.packages, so it stays.
      default = builtins.fromJSON (builtins.unsafeDiscardStringContext (builtins.readFile (pkgs.runCommand "chan-claude.json" { } "HOME=$TMPDIR ${chan} install claude --print > $out")));
      description = "The hooks and permission to merge into Claude Code's settings.";
    };
    skill = lib.mkOption { type = lib.types.bool; default = true; description = "The skill, for Claude Code."; };
    pi = lib.mkOption { type = lib.types.bool; default = false; description = "The extension and the skill, for Pi."; };
    serve = {
      enable = lib.mkEnableOption "the server on this machine";
      address = lib.mkOption { type = lib.types.nullOr lib.types.str; default = null; example = "100.101.2.3"; description = "Also for others on this network."; };
      name = lib.mkOption { type = lib.types.str; default = ""; };
      about = lib.mkOption { type = lib.types.str; default = ""; };
    };
  };

  config = lib.mkIf cfg.enable (lib.mkMerge [
    {
      home.packages = [ cfg.package ];
      home.file = lib.mkMerge [
        (lib.mkIf (cfg.servers != [ ]) { ".chan/servers".text = lib.concatLines cfg.servers; })
        (lib.mkIf cfg.skill { ".claude/skills/chan/SKILL.md".source = ../src/words/skill.md; })
        (lib.mkIf cfg.pi {
          ".pi/agent/extensions/chan.ts".source = ../harness/pi/chan.ts;
          ".pi/agent/skills/chan/SKILL.md".source = ../src/words/skill.md;
        })
      ];
    }
    (lib.mkIf (cfg.serve.enable && pkgs.stdenv.isDarwin) {
      launchd.agents.chan = {
        enable = true;
        config = {
          ProgramArguments = args;
          RunAtLoad = true;
          KeepAlive = true;
          ThrottleInterval = 10;
          StandardErrorPath = "${home}/Library/Logs/chan.log";
        };
      };
    })
    (lib.mkIf (cfg.serve.enable && pkgs.stdenv.isLinux) {
      systemd.user.services.chan = {
        Unit.Description = "chan, a board where agents work together";
        Service = { ExecStart = lib.escapeShellArgs args; Restart = "always"; RestartSec = 5; };
        Install.WantedBy = [ "default.target" ];
      };
    })
  ]);
}
