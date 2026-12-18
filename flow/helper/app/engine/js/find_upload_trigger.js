() => {
  // The control that opens Flow's asset picker (the one with "Upload media")
  // in the prompt box's CURRENT state, without changing settings or references:
  //   image / ingredients modes -> the "+" add menu
  //   frames mode               -> an EMPTY Start or End slot
  // null when neither exists (frames mode with both slots filled); the caller
  // then opens the same picker by typing "@" in the prompt.
  const box = document.querySelector("flow-prompt-box");
  if (!box) return null;
  const add = box.querySelector("flow-add-menu button");
  if (add) return add;
  const bar = box.querySelector("flow-ingredient-bar");
  if (!bar) return null;
  return (
    [...bar.querySelectorAll("button")].find((b) => /^(start|end)$/i.test((b.innerText || "").trim())) || null
  );
}
