import React from "react";

export interface CardProps extends React.HTMLAttributes<HTMLDivElement> {
  interactive?: boolean;
  padding?: string;
}

export const Card: React.FC<CardProps> = ({
  interactive = false,
  padding = "16px",
  className = "",
  style,
  children,
  ...rest
}) => {
  return (
    <div
      className={`any-card ${interactive ? "any-card--interactive" : ""} ${className}`.trim()}
      style={{ padding, ...style }}
      {...rest}
    >
      {children}
    </div>
  );
};
