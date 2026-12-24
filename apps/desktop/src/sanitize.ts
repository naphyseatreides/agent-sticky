let domPurifyPromise: Promise<typeof import("dompurify")["default"]> | undefined;

function loadDOMPurify() {
  domPurifyPromise ??= import("dompurify").then((mod) => mod.default);
  return domPurifyPromise;
}

const ALLOWED_ELEMENTS = [
  "h1",
  "h2",
  "h3",
  "h4",
  "p",
  "br",
  "hr",
  "ul",
  "ol",
  "li",
  "blockquote",
  "pre",
  "code",
  "strong",
  "b",
  "em",
  "i",
  "del",
  "a",
  "table",
  "thead",
  "tbody",
  "tr",
  "th",
  "td",
];

const ALLOWED_ATTRIBUTES = ["href", "title", "class", "rel", "target"];

/**
 * Safely sanitizes untrusted agent HTML/Markdown output using the native
 * Element.setHTML() Sanitizer API when available, falling back to DOMPurify
 * with strict flags matching native sanitizer stripping behavior.
 */
export async function safeSetHTML(el: HTMLElement, untrustedHtml: string): Promise<void> {
  if ("setHTML" in Element.prototype) {
    (
      el as HTMLElement & {
        setHTML: (
          html: string,
          opts?: { sanitizer: { elements: string[]; attributes: string[] } },
        ) => void;
      }
    ).setHTML(untrustedHtml, {
      sanitizer: {
        elements: ALLOWED_ELEMENTS,
        attributes: ALLOWED_ATTRIBUTES,
      },
    });
    return;
  }

  const DOMPurify = await loadDOMPurify();
  el.innerHTML = DOMPurify.sanitize(untrustedHtml, {
    ALLOWED_TAGS: [...ALLOWED_ELEMENTS, "#text"],
    ALLOWED_ATTR: ALLOWED_ATTRIBUTES,
    ALLOW_ARIA_ATTR: false,
    ALLOW_DATA_ATTR: false,
    KEEP_CONTENT: false,
  });
}
