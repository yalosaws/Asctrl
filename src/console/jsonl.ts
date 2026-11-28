#!/usr/bin/env node
import { createInterface } from "node:readline";
import { once } from "node:events";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";
import { z } from "zod";
import { createAsctrlServer, createLocalLink } from "./mcp-server.ts";

// A persistent subprocess interface for agents that can exchange JSON but do not implement MCP.
const request = z.discriminatedUnion("op", [
  z.object({ op: z.literal("list") }),
  z.object({ op: z.literal("call"), name: z.string(), arguments: z.record(z.string(), z.unknown()).optional() }),
]);
const client = new Client({ name: process.env.TECH_NAME || "Asctrl JSONL", version: "0.2.0" });
const link = createLocalLink();
const server = createAsctrlServer({ link });
const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair();
await server.connect(serverTransport);
await client.connect(clientTransport);
const input = createInterface({ input: process.stdin, crlfDelay: Infinity });
try {
  for await (const raw of input) {
    // Windows PowerShell 5.1 starts what it pipes to a program with a UTF-8 byte order mark
    const line = raw.replace(/^\uFEFF/, "");
    if (!line.trim()) continue;
    let response;
    try {
      const data = request.parse(JSON.parse(line));
      response = data.op === "list"
        ? { ok: true, tools: (await client.listTools()).tools }
        : await client.callTool({ name: data.name, arguments: data.arguments ?? {} }, undefined, { timeout: 660_000 })
          .then((result) => ({ ok: !result.isError, result }));
    } catch (error) {
      response = { ok: false, error: error instanceof Error ? error.message : String(error) };
    }
    if (!process.stdout.write(JSON.stringify(response) + "\n")) await once(process.stdout, "drain");
  }
} finally {
  input.close();
  link.client.disconnect();
  await client.close();
  await server.close();
}
