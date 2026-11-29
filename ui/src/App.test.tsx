import { render, screen } from '@testing-library/react';
import App from './App';

describe('App', () => {
  it('renders', () => {
    render(<App />);
    expect(screen.getByRole('main', { name: 'Switchyard' })).toBeInTheDocument();
  });
});
