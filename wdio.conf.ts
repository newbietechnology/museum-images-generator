import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";

const TAURI_DRIVER_HOST = "127.0.0.1";
const TAURI_DRIVER_PORT = 4444;

const binaryExt = process.platform === "win32" ? ".exe" : "";
const appBinaryPath = path.resolve(
  import.meta.dirname,
  "src-tauri",
  "target",
  "debug",
  `museum-image-generator${binaryExt}`,
);

let tauriDriverProcess: ChildProcess | null = null;

function waitForPort(host: string, port: number, timeoutMs = 10_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;

  return new Promise((resolve, reject) => {
    const attempt = () => {
      const socket = net.createConnection({ host, port });
      socket.once("connect", () => {
        socket.destroy();
        resolve();
      });
      socket.once("error", () => {
        socket.destroy();
        if (Date.now() >= deadline) {
          reject(
            new Error(
              `Timed out waiting for tauri-driver on ${host}:${port} after ${timeoutMs}ms`,
            ),
          );
          return;
        }
        setTimeout(attempt, 100);
      });
    };

    attempt();
  });
}

function stopTauriDriver(): void {
  if (!tauriDriverProcess) {
    return;
  }
  const proc = tauriDriverProcess;
  tauriDriverProcess = null;

  if (proc.exitCode === null && !proc.killed) {
    proc.kill();
  }
}

export const config: WebdriverIO.Config = {
  hostname: TAURI_DRIVER_HOST,
  port: TAURI_DRIVER_PORT,
  specs: ["./e2e/specs/**/*.e2e.ts"],
  maxInstances: 1,
  capabilities: [
    {
      maxInstances: 1,
      "wdio:enforceWebDriverClassic": true,
      "tauri:options": {
        application: appBinaryPath,
      },
    } as WebdriverIO.Capabilities,
  ],
  logLevel: "warn",
  reporters: ["spec"],
  framework: "mocha",
  mochaOpts: {
    ui: "bdd",
    timeout: 60_000,
  },
  onPrepare() {
    if (process.env.SKIP_TAURI_BUILD === "1") {
      return;
    }
    if (fs.existsSync(appBinaryPath) && process.env.FORCE_TAURI_BUILD !== "1") {
      return;
    }

    const pnpmBin = process.platform === "win32" ? "pnpm.cmd" : "pnpm";
    const result = spawnSync(
      pnpmBin,
      ["tauri", "build", "--debug", "--no-bundle"],
      {
        cwd: import.meta.dirname,
        stdio: "inherit",
        shell: process.platform === "win32",
      },
    );

    if (result.status !== 0) {
      throw new Error(
        `Failed to build debug Tauri binary (exit code ${result.status ?? "unknown"})`,
      );
    }
  },
  async beforeSession() {
    const args = ["--port", String(TAURI_DRIVER_PORT)];
    if (process.env.MSEDGEDRIVER_PATH) {
      args.push("--native-driver", process.env.MSEDGEDRIVER_PATH);
    }

    tauriDriverProcess = spawn("tauri-driver", args, {
      stdio: ["ignore", "pipe", "pipe"],
    });

    tauriDriverProcess.stderr?.on("data", (chunk: Buffer) => {
      const text = chunk.toString("utf8").trim();
      if (text.length > 0) {
        process.stderr.write(`[tauri-driver] ${text}\n`);
      }
    });

    await waitForPort(TAURI_DRIVER_HOST, TAURI_DRIVER_PORT);
  },
  afterSession() {
    stopTauriDriver();
  },
  onComplete() {
    stopTauriDriver();
  },
};
