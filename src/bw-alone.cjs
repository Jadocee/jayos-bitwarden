// bw-alone.cjs: has a bw that jayos-bitwarden runs reach no server.
//
// WHY. jayos-bitwarden asks bw whether a master password is the account's own
// by having it unlock a copy of its data file (THE MASTER PASSWORD, ASKED FOR
// AGAIN, in src/jayos-bitwarden). An unlock can do more than that. Where the
// server asks for it, it moves an account that makes its key the old, quick
// way to a stronger one, and that is a change on the server
// (minimum-kdf-migration.ts in bitwarden/clients' libs/common, read): made
// from a copy that is thrown away, it would leave the account's own data file
// with a key the server no longer has. And a password asked for to copy a
// secret is nothing any server is told of.
//
// WHAT IT DOES. No socket of bw's is connected: each fails as on a machine
// with no network, once whoever asked for it has had the time to listen for
// that. Every request bw makes, through node's http and https, a proxy or
// fetch, is a net.Socket that connects, and a name is looked up only by one,
// so none is looked up either.
//
// jayos-bitwarden loads it with --require in NODE_OPTIONS, from the package's
// own directory, which only root writes, into that one bw alone and only where
// bw is a script for node.
"use strict";

const { Socket } = require("node:net");

Socket.prototype.connect = function () {
  const refused = new Error("connect ENETUNREACH, since this bw is to reach no server");
  refused.code = "ENETUNREACH";
  process.nextTick(() => this.destroy(refused));
  return this;
};
