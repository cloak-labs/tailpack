export function FAQ({ open = false }) {
  return (
    <details open={open} className="border-b py-6">
      <summary className="cursor-pointer font-semibold">A question</summary>
      <p className={open ? 'block text-slate-600' : 'hidden'}>An answer</p>
    </details>
  );
}
