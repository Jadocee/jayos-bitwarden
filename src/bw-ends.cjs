// bw-ends.cjs: has a bw that jayos-bitwarden runs end once it has answered.
//
// WHY. bw is a Node program, and Node ends a program when nothing is left for
// it to wait for. bw's own streams each leave a timer of a second running
// after they are done with (RxJS's share with a resetOnRefCountZero timer,
// all through its state and configuration code, read), so a bw that has
// printed its whole answer stays for one or two seconds more, with the vault's
// key and whatever it decrypted still in its memory. jayos-bitwarden reads an
// answer to its end, so every verb waited for that too: longer, on a fast
// machine, than the answer took.
//
// AND A SERVER THAT SAYS NOTHING. bw fetches its server's configuration again
// once an hour, answers without it after 800 ms, and leaves the request
// running (config.service.ts in bitwarden/clients' libs/common, read). On a
// network that swallows packets nothing ends that request, so bw never ended
// either, and the verb waiting for it hung.
//
// WHAT IT DOES. bw has answered when it has set the status it will exit with,
// which it does after its last write (base-program.ts in its apps/cli, read).
// From then on the intervals hold nothing up. RxJS keeps every timer of its
// own as an interval, and nothing else in bw waits on one: a write that waits
// for the lock on bw's data file waits on a setTimeout, and a file being
// written is a request of its own, so both still hold bw until they are done.
// And where a network request is the last thing left a second after the
// answer, bw exits: that second is the shortest bw stayed before, so nothing
// is cut off that used to be let finish in it.
//
// WHAT IT DOES NOT. It reads none of bw's data, changes nothing bw says, and
// ends nothing early where bw does not say it has answered: `bw serve`, a
// question at a terminal, or a later bw that keeps its status some other way
// go on as they are, and so does a request under a node that cannot say what
// is left. jayos-bitwarden loads it with --require in NODE_OPTIONS, from the
// package's own directory, which only root writes, and only into a bw that is
// a script for node.
"use strict";

const GRACE_MS = 1000;
const LOOK_MS = 10;

const { setInterval, clearInterval } = globalThis;
const intervals = new Set();
let answeredAt = 0;

globalThis.setInterval = function (...args) {
  const timer = Reflect.apply(setInterval, globalThis, args);
  if (answeredAt > 0) {
    timer.unref();
  } else {
    intervals.add(timer);
  }
  return timer;
};
globalThis.clearInterval = function (timer) {
  intervals.delete(timer);
  return Reflect.apply(clearInterval, globalThis, [timer]);
};

// What a request to a server leaves active, by Node's own names for it.
const NETWORK = /^(TCP|TLS|GetAddrInfo|GetNameInfo|QueryReqWrap|DNSCHANNEL|HTTP)/;
// The three standard streams, which are open for as long as bw runs.
const STREAMS = /^(PipeWrap|TTYWrap)$/;

const look = setInterval(() => {
  if (process.exitCode === undefined) {
    return;
  }
  if (answeredAt === 0) {
    answeredAt = performance.now();
    for (const timer of intervals) {
      timer.unref();
    }
    intervals.clear();
    return;
  }
  if (performance.now() - answeredAt < GRACE_MS || typeof process.getActiveResourcesInfo !== "function") {
    return;
  }
  const left = process.getActiveResourcesInfo().filter((name) => !STREAMS.test(name));
  if (left.every((name) => NETWORK.test(name))) {
    process.exit();
  }
}, LOOK_MS);
look.unref();
