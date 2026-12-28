// @ts-expect-error @hpcc-js/wasm-graphviz types are not installed transitively
import { Graphviz } from "@hpcc-js/wasm/graphviz";

interface GraphvizInstance {
    dot(src: string, format?: "svg"): string;
}

interface WorkerScope {
    onmessage: ((event: MessageEvent<string>) => void) | null;
    postMessage(message: { ok: true; svg: string } | { ok: false; error: string }): void;
}

const workerScope = self as unknown as WorkerScope;

workerScope.onmessage = async (event: MessageEvent<string>) => {
    try {
        const graphviz = await (Graphviz as { load: () => Promise<GraphvizInstance> }).load();
        const svg = graphviz.dot(event.data, "svg");
        workerScope.postMessage({ ok: true, svg });
    } catch (err) {
        workerScope.postMessage({
            ok: false,
            error: err instanceof Error ? err.message : String(err),
        });
    }
};
