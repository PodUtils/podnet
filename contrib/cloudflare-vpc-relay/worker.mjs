// Cloudflare Worker + Workers VPC TCP relay for podnet WARP.
//
// podnet opens wss://<worker>/connect/<warp-front-door>/443 with the
// X-Relay-Token header and carries the TLS of WARP as WebSocket binary
// messages. This Worker dials that front door through the Workers VPC
// network binding (cf1:network), so Cloudflare Gateway egress reaches it
// instead of the intercepted host. The Worker accepts only the WARP MASQUE
// front doors on port 443 and uses no Durable Objects or KV.

const WARP_PORT = 443;

function isWarpFrontDoor(host) {
  const parts = host.split(".");
  if (parts.length !== 4) return false;
  for (const part of parts) {
    if (!/^(0|[1-9][0-9]{0,2})$/.test(part)) return false;
    if (Number(part) > 255) return false;
  }
  // The WARP MASQUE front doors are in 162.159.192.0/18.
  return parts[0] === "162" && parts[1] === "159" && Number(parts[2]) >= 192;
}

function constantTimeEqual(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) return false;
  const left = new TextEncoder().encode(a);
  const right = new TextEncoder().encode(b);
  if (left.length !== right.length) return false;
  let diff = 0;
  for (let i = 0; i < left.length; i++) diff |= left[i] ^ right[i];
  return diff === 0;
}

function json(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

async function relay(env, ctx, host, port) {
  let sock;
  try {
    sock = await env.EGRESS.connect({ hostname: host, port });
  } catch (err) {
    return json(502, { error: "vpc-connect-failed", detail: String(err) });
  }

  const pair = new WebSocketPair();
  const [client, server] = Object.values(pair);
  server.binaryType = "arraybuffer";
  server.accept({ allowHalfOpen: true });

  const writer = sock.writable.getWriter();
  let writeChain = Promise.resolve();
  let wsClosed = false;

  const fail = (code, reason) => {
    if (wsClosed) return;
    wsClosed = true;
    try { server.close(code, reason); } catch {}
    writeChain = writeChain
      .then(() => writer.close())
      .catch(() => {});
  };

  server.addEventListener("message", (event) => {
    if (wsClosed) return;
    let data = event.data;
    if (typeof data === "string") {
      fail(1003, "binary frames required");
      return;
    }
    if (!(data instanceof ArrayBuffer)) {
      if (ArrayBuffer.isView(data)) {
        data = data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength);
      } else {
        fail(1003, "binary frames required");
        return;
      }
    }
    writeChain = writeChain
      .then(async () => {
        if (data.byteLength) await writer.write(data);
      })
      .catch(() => fail(1011, "tcp write failed"));
  });

  server.addEventListener("close", () => {
    if (wsClosed) return;
    wsClosed = true;
    writeChain = writeChain.then(() => writer.close()).catch(() => {});
  });
  server.addEventListener("error", () => {
    if (wsClosed) return;
    wsClosed = true;
    writeChain = writeChain.then(() => writer.abort()).catch(() => {});
  });

  const pump = async () => {
    const reader = sock.readable.getReader();
    try {
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        if (value && value.byteLength && !wsClosed) server.send(value);
      }
    } catch {
      // The VPC connection failed; close both sides below.
    } finally {
      reader.releaseLock();
      try { await writeChain; } catch {}
      try { await writer.close(); } catch {}
      if (!wsClosed) {
        wsClosed = true;
        try { server.close(1000, "eof"); } catch {}
      }
    }
  };
  ctx.waitUntil(pump());

  return new Response(null, { status: 101, webSocket: client });
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (url.pathname === "/health") {
      return json(200, { ok: true });
    }
    if (url.pathname === "/") {
      return json(200, { service: "podnet-cloudflare-vpc-relay" });
    }
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
      return json(426, { error: "websocket-upgrade-required" });
    }
    const expected = env.RELAY_TOKEN;
    if (typeof expected !== "string" || expected.length === 0) {
      return json(500, { error: "relay-token-not-configured" });
    }
    if (!constantTimeEqual(request.headers.get("X-Relay-Token") ?? "", expected)) {
      return json(403, { error: "forbidden" });
    }
    const match = /^\/connect\/([^/]+)\/([0-9]{1,5})$/.exec(url.pathname);
    if (!match) {
      return json(404, { error: "target-not-allowed" });
    }
    const host = match[1];
    const port = Number(match[2]);
    if (port !== WARP_PORT || !isWarpFrontDoor(host)) {
      return json(403, { error: "target-not-allowed" });
    }
    return relay(env, ctx, host, port);
  },
};
