import * as assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { runInNewContext } from "node:vm";

import type { Context } from ".";

// Exercise the actual browser bundle, without Node's module loader in the worker.
async function render(dot: string, simplify: boolean) {
    const code = readFileSync(join(__dirname, "../../crate_graph_worker.js"), "utf8");
    type Result = { svg?: string; error?: string };
    let result: Result | undefined;
    await runInNewContext(code + "\nself.onmessage({ data });", {
        self: { postMessage: (message: Result) => (result = message) },
        data: { dot, simplify },
        crypto,
        TextDecoder,
        TextEncoder,
    });
    assert.ok(result);
    return result;
}

export async function getTests(ctx: Context) {
    await ctx.suite("Crate graph worker", (suite) => {
        suite.addTest("hides transitive edges only when requested", async () => {
            const dot = "digraph { a -> b; b -> c; a -> c; isolated; }";
            for (const simplify of [true, false]) {
                const { svg } = await render(dot, simplify);
                assert.ok(svg);
                assert.equal(svg.includes("<title>a&#45;&gt;c</title>"), !simplify);
                assert.equal(svg.match(/class="node"/g)?.length, 4);
                assert.equal(svg.match(/class="edge"/g)?.length, simplify ? 2 : 3);
            }
        });

        suite.addTest("handles cyclic graphs", async () => {
            const dot = "digraph { a -> b; b -> a; a -> a; }";
            for (const simplify of [true, false]) {
                const { svg } = await render(dot, simplify);
                assert.ok(svg);
                assert.equal(svg.match(/class="node"/g)?.length, 2);
            }
        });

        suite.addTest("reports invalid DOT", async () => {
            const result = await render("digraph {", true);
            assert.ok(result.error);
        });
    });
}
