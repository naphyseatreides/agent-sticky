import { GlobalWorkerOptions, getDocument, type PDFDocumentProxy } from "pdfjs-dist";
import workerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";

GlobalWorkerOptions.workerSrc = workerUrl;

export async function renderPdfViewer(
  container: HTMLElement,
  attachmentUrl: string,
  filename: string,
  onOpenExternal: () => void,
): Promise<void> {
  container.replaceChildren();

  const loading = document.createElement("p");
  loading.className = "viewer-status";
  loading.textContent = `PDF yükleniyor: ${filename}…`;
  container.appendChild(loading);

  try {
    const resp = await fetch(attachmentUrl);
    if (!resp.ok) {
      throw new Error(`HTTP ${resp.status}`);
    }
    const bytes = new Uint8Array(await resp.arrayBuffer());
    const pdf: PDFDocumentProxy = await getDocument({ data: bytes }).promise;

    let currentPage = 1;
    let zoom = 1.0;

    container.replaceChildren();

    const toolbar = document.createElement("div");
    toolbar.className = "viewer-toolbar pdf-toolbar";

    const prevBtn = document.createElement("button");
    prevBtn.type = "button";
    prevBtn.className = "mini-btn";
    prevBtn.textContent = "◀";
    prevBtn.setAttribute("aria-label", "Önceki sayfa");

    const pageInfo = document.createElement("span");
    pageInfo.className = "pdf-page-info";

    const nextBtn = document.createElement("button");
    nextBtn.type = "button";
    nextBtn.className = "mini-btn";
    nextBtn.textContent = "▶";
    nextBtn.setAttribute("aria-label", "Sonraki sayfa");

    const zoomOutBtn = document.createElement("button");
    zoomOutBtn.type = "button";
    zoomOutBtn.className = "mini-btn";
    zoomOutBtn.textContent = "−";
    zoomOutBtn.setAttribute("aria-label", "Küçült");

    const zoomInBtn = document.createElement("button");
    zoomInBtn.type = "button";
    zoomInBtn.className = "mini-btn";
    zoomInBtn.textContent = "+";
    zoomInBtn.setAttribute("aria-label", "Büyüt");

    const openBtn = document.createElement("button");
    openBtn.type = "button";
    openBtn.className = "mini-btn";
    openBtn.textContent = "PDF Aç ↗";

    toolbar.append(prevBtn, pageInfo, nextBtn, zoomOutBtn, zoomInBtn, openBtn);

    const stage = document.createElement("div");
    stage.className = "pdf-stage";

    const canvas = document.createElement("canvas");
    canvas.className = "pdf-canvas";
    stage.appendChild(canvas);

    container.append(toolbar, stage);

    const drawPage = async () => {
      const page = await pdf.getPage(currentPage);
      const baseViewport = page.getViewport({ scale: 1 });
      const targetWidth = Math.max(240, (stage.clientWidth || 320) - 12);
      const fitScale = (targetWidth / baseViewport.width) * zoom;
      const dpr = window.devicePixelRatio || 1;
      const viewport = page.getViewport({ scale: fitScale * dpr });

      canvas.width = Math.floor(viewport.width);
      canvas.height = Math.floor(viewport.height);
      canvas.style.width = `${Math.floor(viewport.width / dpr)}px`;
      canvas.style.height = `${Math.floor(viewport.height / dpr)}px`;

      const ctx = canvas.getContext("2d");
      if (ctx) {
        await page.render({ canvasContext: ctx, canvas, viewport }).promise;
      }

      pageInfo.textContent = `Sayfa ${currentPage} / ${pdf.numPages}`;
      prevBtn.disabled = currentPage <= 1;
      nextBtn.disabled = currentPage >= pdf.numPages;
    };

    prevBtn.addEventListener("click", () => {
      if (currentPage > 1) {
        currentPage -= 1;
        void drawPage();
      }
    });
    nextBtn.addEventListener("click", () => {
      if (currentPage < pdf.numPages) {
        currentPage += 1;
        void drawPage();
      }
    });
    zoomOutBtn.addEventListener("click", () => {
      zoom = Math.max(0.6, Number((zoom - 0.2).toFixed(2)));
      void drawPage();
    });
    zoomInBtn.addEventListener("click", () => {
      zoom = Math.min(2.6, Number((zoom + 0.2).toFixed(2)));
      void drawPage();
    });
    openBtn.addEventListener("click", onOpenExternal);

    await drawPage();
  } catch (err) {
    container.replaceChildren();
    const msg = document.createElement("p");
    msg.className = "viewer-status";
    msg.textContent = `PDF önizleme hatası: ${String(err)}`;
    const fallbackBtn = document.createElement("button");
    fallbackBtn.type = "button";
    fallbackBtn.className = "mini-btn";
    fallbackBtn.textContent = "Varsayılan PDF Okuyucuda Aç ↗";
    fallbackBtn.addEventListener("click", onOpenExternal);
    container.append(msg, fallbackBtn);
  }
}
