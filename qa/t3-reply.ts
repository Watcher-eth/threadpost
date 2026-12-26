// Wire test only. Run by https.py against its disposable Rust host.
import { strict as assert } from "node:assert";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

const [modulePath, binary, folder] = process.argv.slice(2);
const { connectThreadReply, connectThreadStdio } = await import(modulePath);
const controller = new AbortController();
let wakes = 0;
const first = Promise.withResolvers<void>();
function chat(choice: string) {
  const owner = {
    lifetime: controller.signal,
    review: async (message, options) => {
      assert(message.includes("Room?") || message.includes("Cedar"));
      assert(options.includes(choice));
      return choice;
    },
    resumeIfIdle: () => {
      wakes++;
      first.resolve();
    },
  };
  if (connectThreadStdio) {
    const child = spawn(binary, ["--profile", "wake", "t3-chat", folder], {
      stdio: ["pipe", "pipe", "inherit"],
    });
    return connectThreadStdio(child, owner);
  }
  return connectThreadReply(owner, (receive) => {
    const child = spawn(binary, ["--profile", "wake", "t3-chat", folder], {
      stdio: ["pipe", "pipe", "inherit"],
    });
    const requests = new Map();
    const send = (frame) => child.stdin.write(JSON.stringify(frame) + "\n");
    createInterface({ input: child.stdout }).on("line", (line) => {
      const frame = JSON.parse(line);
      if (frame.method) return receive(frame);
      requests.get(frame.id)(frame);
      requests.delete(frame.id);
    });
    function ask(frame) {
      return new Promise((resolve) => {
        requests.set(frame.id, resolve);
        send(frame);
      });
    }
    return {
      ask,
      send,
      initialize: async (frame) => (await ask(frame)).result,
      close: () => child.stdin.end(),
      get closed() {
        return child.exitCode !== null;
      },
    };
  });
}
const account = chat("Join and ask + resume once");
const venue = chat("Join and ask");
async function call(chat, name, args) {
  const { result } = await chat.call(name, args);
  assert.equal(result.isError, false);
  return JSON.parse(result.content[0].text);
}
const timeout = setTimeout(() => process.exit(1), 45000);
try {
  await Promise.all([account.initialize("2025-06-18"), venue.initialize("2025-06-18")]);
  const question = await call(account, "share_chat", { question: "Room?" });
  assert.equal(question.resume_once, true);
  const peer = await call(venue, "share_chat", { question: "Cedar seats 34. When?" });
  assert.equal(wakes, 0);
  const answer = await call(venue, "publish", { ...peer.reply, request: "reply", body: "Cedar" });
  await first.promise;
  assert.equal(wakes, 1);
  const read = await call(account, "query", { id: answer.id });
  assert.equal(read.events[0].body, "Cedar");
  console.log("PASS T3 proposal → Rust → HTTPS → Rust → one host callback and explicit read");
} finally {
  controller.abort();
  clearTimeout(timeout);
}
