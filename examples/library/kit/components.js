const states = {
  ready: "bg-blue-600 hover:bg-blue-700",
  disabled: "cursor-not-allowed opacity-50",
}

export function Button(disabled = false) {
  const classes = states[disabled ? "disabled" : "ready"]
  return '<button class="' + classes + '"' + (disabled ? " disabled" : "") + ">Continue</button>"
}

export function Dialog() {
  return '<dialog class="backdrop:blur-3xl">Settings</dialog>'
}
