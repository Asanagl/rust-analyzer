import { Graphviz } from "@hpcc-js/wasm-graphviz";

self.onmessage = async ({ data }: MessageEvent<{ dot: string; simplify: boolean }>) => {
    try {
        const graphviz = await Graphviz.load();
        // Stagger leaf crates so hundreds of examples don't end up on a single row.
        const input = data.simplify ? graphviz.unflatten(graphviz.tred(data.dot).out, 6) : data.dot;
        self.postMessage({ svg: graphviz.dot(input) });
    } catch (error) {
        self.postMessage({ error: String(error) });
    }
};
