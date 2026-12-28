/// <reference lib="dom" />
// @ts-expect-error d3 is untyped
import { select, transition, zoom, zoomIdentity } from "d3";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
const d3Select: any = select;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const d3Transition: any = transition;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const d3Zoom: any = zoom;

type WorkerResult = { ok: true; svg: string } | { ok: false; error: string };

const dotElement = document.getElementById("graph-data");
const graphContainer = document.getElementById("graph");
const statusElement = document.getElementById("status");

if (dotElement?.textContent && graphContainer) {
    const dot = JSON.parse(dotElement.textContent) as string;
    const workerUri = graphContainer.dataset["workerUri"];

    d3Select(window).on("copy", (event: ClipboardEvent) => {
        event.clipboardData?.setData("text/plain", dot);
        event.preventDefault();
    });

    const showError = (message: string) => {
        if (!statusElement) {
            return;
        }
        statusElement.hidden = false;
        statusElement.classList.add("error");
        statusElement.textContent = `Failed to render crate graph: ${message}`;
    };

    const mountSvg = (svgText: string) => {
        const parsed = new DOMParser().parseFromString(svgText, "image/svg+xml");
        if (parsed.documentElement.tagName.toLowerCase() !== "svg") {
            throw new Error("Graphviz returned invalid SVG output");
        }
        const importedSvg = document.importNode(parsed.documentElement, true);
        importedSvg.removeAttribute("width");
        importedSvg.removeAttribute("height");

        const graphGroup = importedSvg.querySelector("g.graph");
        const viewport = document.createElementNS("http://www.w3.org/2000/svg", "g");
        viewport.classList.add("zoom-viewport");
        if (graphGroup) {
            graphGroup.parentNode?.insertBefore(viewport, graphGroup);
            viewport.appendChild(graphGroup);
        }

        graphContainer.replaceChildren(importedSvg);
        if (statusElement) {
            statusElement.hidden = true;
        }

        const svgSelection = d3Select(importedSvg);
        const viewportSelection = d3Select(viewport);
        const zoomBehavior = d3Zoom()
            .scaleExtent([0.1, Infinity])
            .on("zoom", (event: { transform: unknown }) => {
                viewportSelection.attr("transform", event.transform);
            });
        svgSelection.call(zoomBehavior);

        d3Select(window).on("click", (event: MouseEvent) => {
            if (event.ctrlKey) {
                svgSelection
                    .transition(d3Transition().duration(100))
                    .call(zoomBehavior.transform, zoomIdentity);
            }
        });
    };

    let worker: Worker | undefined;
    let blobUrl: string | undefined;
    const cleanup = () => {
        worker?.terminate();
        worker = undefined;
        if (blobUrl) {
            URL.revokeObjectURL(blobUrl);
            blobUrl = undefined;
        }
    };

    const render = async () => {
        try {
            if (!workerUri) {
                throw new Error("Missing crate graph worker URI");
            }
            const response = await fetch(workerUri);
            if (!response.ok) {
                throw new Error(
                    `Failed to load worker (${response.status} ${response.statusText})`,
                );
            }
            const code = await response.text();
            blobUrl = URL.createObjectURL(new Blob([code], { type: "application/javascript" }));
            worker = new Worker(blobUrl);
            worker.onmessage = (event: MessageEvent<WorkerResult>) => {
                const result = event.data;
                cleanup();
                if (!result.ok) {
                    showError(result.error);
                    return;
                }
                try {
                    mountSvg(result.svg);
                } catch (err) {
                    showError(err instanceof Error ? err.message : String(err));
                }
            };
            worker.onerror = (event: ErrorEvent) => {
                cleanup();
                showError(event.message || "Crate graph worker failed");
            };
            worker.postMessage(dot);
        } catch (err) {
            cleanup();
            showError(err instanceof Error ? err.message : String(err));
        }
    };

    void render();
}
