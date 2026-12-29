import { Graphviz } from "@hpcc-js/wasm-graphviz";

interface WorkerScope {
    onmessage: ((event: MessageEvent<{ dot: string; simplify: boolean }>) => unknown) | null;
    postMessage(message: { svg: string } | { error: string }): void;
}

const worker = self as unknown as WorkerScope;

worker.onmessage = async ({ data }) => {
    try {
        const graphviz = await Graphviz.load();
        // Stagger leaf crates so hundreds of examples don't end up on a single row.
        const input = data.simplify ? graphviz.unflatten(graphviz.tred(data.dot).out, 6) : data.dot;
        worker.postMessage({ svg: graphviz.dot(input) });
    } catch (error) {
        worker.postMessage({ error: String(error) });
    }
};
