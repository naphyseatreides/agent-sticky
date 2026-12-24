import { formatBytes } from "../types.ts";

export function renderImageViewer(
  container: HTMLElement,
  attachmentUrl: string,
  filename: string,
  sizeBytes: number,
  onOpenExternal: () => void,
): void {
  container.replaceChildren();

  const figure = document.createElement("figure");
  figure.className = "image-figure";

  const img = document.createElement("img");
  img.src = attachmentUrl;
  img.alt = filename;
  img.className = "sticky-image";
  img.loading = "eager";

  let zoomed = false;
  img.addEventListener("click", () => {
    zoomed = !zoomed;
    img.classList.toggle("sticky-image-zoomed", zoomed);
  });

  const caption = document.createElement("figcaption");
  caption.className = "image-caption";
  const label = document.createElement("span");
  label.textContent = `${filename} • ${formatBytes(sizeBytes)}`;

  const openBtn = document.createElement("button");
  openBtn.type = "button";
  openBtn.className = "mini-btn";
  openBtn.textContent = "Aç ↗";
  openBtn.addEventListener("click", onOpenExternal);

  caption.append(label, openBtn);
  figure.append(img, caption);
  container.appendChild(figure);
}
