/// <reference lib="dom" />
// @ts-expect-error d3 is untyped
import { select, zoom, zoomIdentity } from "d3";

const graph = document.getElementById("graph")!;
const statusElement = document.querySelector('[role="status"]')!;
const simplify = document.querySelector("input")!;
const dot = JSON.parse(document.getElementById("graph-data")!.textContent!) as string;

// Copy the server's DOT even when the displayed graph is simplified.
window.addEventListener("copy", (event) => {
    event.clipboardData?.setData("text/plain", dot);
    event.preventDefault();
});

function display(source: string) {
    const svg = new DOMParser().parseFromString(source, "image/svg+xml").documentElement;
    const group = svg.querySelector("g.graph");
    if (svg.localName !== "svg" || !group) {
        throw new Error("Invalid Graphviz output");
    }

    // Keep Graphviz's own transform intact when zooming.
    const viewport = document.createElementNS(svg.namespaceURI, "g");
    viewport.append(group);
    svg.append(viewport);
    graph.replaceChildren(svg);

    const behavior = zoom()
        .scaleExtent([0.1, Infinity])
        .on("zoom", ({ transform }: { transform: unknown }) => {
            viewport.setAttribute("transform", String(transform));
        });
    const selection = select(svg).call(behavior);
    window.onclick = (event) => {
        if (event.ctrlKey) {
            selection.transition().duration(100).call(behavior.transform, zoomIdentity);
        }
    };
}

async function render() {
    // VS Code webviews only allow workers loaded from blob or data URLs.
    const response = await fetch(graph.dataset["workerUri"]!);
    if (!response.ok) {
        throw new Error(`Cannot load graph worker (${response.status})`);
    }
    const source = await response.blob();
    let cancel: (() => void) | undefined;
    let displayed: boolean | undefined;
    function layout() {
        cancel?.();
        statusElement.textContent = "Rendering…";
        const url = URL.createObjectURL(source);
        let worker: Worker | undefined;
        const finish = (error = "") => {
            clearTimeout(timer);
            worker?.terminate();
            cancel = undefined;
            if (error && displayed !== undefined) {
                simplify.checked = displayed;
            }
            statusElement.textContent = error;
        };
        const timer = window.setTimeout(() => finish("Graph layout timed out"), 30_000);
        cancel = finish;
        try {
            worker = new Worker(url);
            worker.onerror = (event) => finish(event.message || "Graph layout failed");
            worker.onmessage = ({ data }: MessageEvent<{ svg: string } | { error: string }>) => {
                if ("error" in data) {
                    finish(data.error);
                    return;
                }
                try {
                    display(data.svg);
                    displayed = simplify.checked;
                    finish();
                } catch (error) {
                    finish(String(error));
                }
            };
            worker.postMessage({ dot, simplify: simplify.checked });
        } catch (error) {
            finish(String(error));
        } finally {
            URL.revokeObjectURL(url);
        }
    }
    simplify.onchange = layout;
    layout();
}

void render().catch((error) => {
    statusElement.textContent = String(error);
});
