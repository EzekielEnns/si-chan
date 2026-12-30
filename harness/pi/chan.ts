// chan for Pi: passes Pi's events to `chan hook pi`, and puts the answer into the session.
// No rules in here. Written by `chan install pi`, so change it in the chan repo.
import { type ChildProcess, execFile } from "node:child_process";
import type { ExtensionAPI, ExtensionContext } from "@earendil-works/pi-coding-agent";

const CHAN = process.env.CHAN_BIN ?? "chan"; // the program

/** Runs `chan hook pi EVENT` and gives back what it said, and the code it ended with. */
function hook(event: string, ctx: ExtensionContext, more: object = {}, started?: (child: ChildProcess) => void): Promise<{ out: string; err: string; code: number }> {
	return new Promise((resolve) => {
		const child = execFile(CHAN, ["hook", "pi", event], { cwd: ctx.cwd, env: process.env }, (e, out, err) =>
			resolve({ out: out ?? "", err: err ?? "", code: typeof e?.code === "number" ? e.code : e ? 1 : 0 }),
		);
		child.stdin?.on("error", () => {});
		child.stdin?.end(JSON.stringify({ session_id: ctx.sessionManager.getSessionId(), cwd: ctx.cwd, ...more }));
		started?.(child);
	});
}

export default function (pi: ExtensionAPI) {
	let rules = "";
	let listener: ChildProcess | undefined;

	/** Starts a turn if it's idle, and joins the running one if it isn't. */
	const deliver = (posts: string) =>
		pi.sendMessage({ customType: "chan", content: posts, display: true }, { triggerTurn: true, deliverAs: "steer" });

	const stop = () => {
		listener?.kill();
		listener = undefined;
	};

	/** From the end of a turn to the start of the next. */
	const listen = async (ctx: ExtensionContext) => {
		stop();
		let mine: ChildProcess | undefined;
		const { err, code } = await hook("ended", ctx, {}, (child) => {
			mine = listener = child;
		});
		if (code === 2 && listener === mine && err.trim()) deliver(err.trim());
	};

	pi.on("session_start", async (_event, ctx) => {
		// The commands it runs know from this who they are.
		process.env.CHAN_SESSION = ctx.sessionManager.getSessionId();
		rules = (await hook("opened", ctx)).out.trim();
	});

	pi.on("before_agent_start", async (event, ctx) => {
		stop();
		const { out } = await hook("started", ctx);
		return {
			systemPrompt: rules ? `${event.systemPrompt}\n\n${rules}` : undefined,
			message: out.trim() ? { customType: "chan", content: out.trim(), display: true } : undefined,
		};
	});

	pi.on("tool_result", async (event, ctx) => {
		const { out } = await hook("step", ctx, { tool_input: event.input });
		if (out.trim()) deliver(out.trim());
	});

	pi.on("agent_settled", (_event, ctx) => {
		void listen(ctx);
	});

	pi.on("session_shutdown", async (_event, ctx) => {
		stop();
		await hook("closed", ctx);
	});
}
