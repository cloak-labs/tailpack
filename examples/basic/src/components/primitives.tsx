const buttonStates = {
  ready: 'bg-blue-600 hover:bg-blue-700',
  disabled: 'opacity-50 cursor-not-allowed',
};

export function Button({ children, disabled = false }) {
  return <button className={['rounded-lg px-4 py-2', buttonStates[disabled ? 'disabled' : 'ready']].join(' ')}>{children}</button>;
}

// This sibling export must not appear in the Hero build-time catalog entry.
export function UnusedDialog() {
  return <dialog className="backdrop:blur-3xl" />;
}
