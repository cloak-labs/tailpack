import { Button } from './primitives';

const spacing = 'gap-8 lg:gap-12';

export function Hero() {
  return (
    <section className={['grid lg:grid-cols-2', spacing].join(' ')}>
      <h1 className="text-4xl font-bold">Hello</h1>
      <Button>Get started</Button>
    </section>
  );
}
