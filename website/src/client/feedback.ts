let dismiss: number;
export function toast(message: string) {
  const box = document.getElementById("toast")!;
  box.textContent = message;
  clearTimeout(dismiss);
  dismiss = window.setTimeout(() => { box.textContent = ""; }, 3400);
}

export async function copy(value: string, label = "Copied") {
  try {
    await navigator.clipboard.writeText(value);
    toast(label);
  } catch {
    // When clipboard access is disabled, leave the content selectable.
    const dialog = document.createElement("dialog");
    dialog.setAttribute("aria-label", "Copy manually");
    const text = document.createElement("textarea");
    text.value = value;
    text.readOnly = true;
    text.setAttribute("aria-label", "Copy the selected text");
    text.style.cssText = "width:min(72vw,32rem);height:9rem;margin:20px;display:block";
    const button = document.createElement("button");
    button.textContent = "Close";
    button.className = "action";
    button.style.margin = "0 0 20px 20px";
    button.onclick = () => dialog.close();
    dialog.append(text, button);
    document.body.append(dialog);
    dialog.onclose = () => dialog.remove();
    dialog.showModal();
    text.select();
  }
}

export function saveFile(data: Blob, name: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(data);
  a.download = name;
  a.click();
  window.setTimeout(() => URL.revokeObjectURL(a.href), 5000);
}
