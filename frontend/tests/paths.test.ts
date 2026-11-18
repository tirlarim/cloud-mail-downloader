import assert from "node:assert/strict"
import test from "node:test"
import { canUseFinder } from "../src/lib/paths.ts"

test("Finder requires both backend support and a local browser address", () => {
  for (const hostname of ["localhost", "127.0.0.1", "[::1]", "::1"]) {
    assert.equal(canUseFinder(true, hostname), true)
    assert.equal(canUseFinder(false, hostname), false)
  }
  for (const hostname of [
    "downloads.example",
    "192.168.1.10",
    "localhost.example",
    "127.0.0.1.example",
    "cloud-mail.local",
  ]) {
    assert.equal(canUseFinder(true, hostname), false)
  }
})
