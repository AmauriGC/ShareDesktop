use toml::{Table, Value};

/// Lee una tabla sin fiarse de ella. Lo que falta no es un problema; lo que no vale, sí.
pub struct Reader<'a> {
    table: Option<&'a Table>,
    path: String,
    problems: &'a mut Vec<String>,
}

impl<'a> Reader<'a> {
    pub fn new(table: &'a Table, problems: &'a mut Vec<String>) -> Self {
        Self {
            table: Some(table),
            path: String::new(),
            problems,
        }
    }

    pub fn section(&mut self, name: &str) -> Reader<'_> {
        let path = format!("{}{name}.", self.path);
        let table = match self.table.and_then(|table| table.get(name)) {
            Some(Value::Table(table)) => Some(table),
            Some(_) => {
                self.problems
                    .push(format!("{}{name} debía ser una sección", self.path));
                None
            }
            None => None,
        };
        Reader {
            table,
            path,
            problems: self.problems,
        }
    }

    pub fn names(&self) -> Vec<String> {
        self.table
            .map_or_else(Vec::new, |table| table.keys().cloned().collect())
    }

    fn read<T>(&mut self, name: &str, convert: impl FnOnce(&Value) -> Option<T>) -> Option<T> {
        let value = self.table?.get(name)?;
        let converted = convert(value);
        if converted.is_none() {
            // El valor no se repite entero: puede ser enorme o llevar cualquier cosa.
            self.problems
                .push(format!("{}{name} tiene un valor no válido", self.path));
        }
        converted
    }

    pub fn text<T>(&mut self, name: &str, parse: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        self.read(name, |value| parse(value.as_str()?))
    }

    pub fn number(&mut self, name: &str, valid: impl FnOnce(u32) -> bool) -> Option<u32> {
        self.read(name, |value| {
            u32::try_from(value.as_integer()?)
                .ok()
                .filter(|&number| valid(number))
        })
    }

    pub fn flag(&mut self, name: &str) -> Option<bool> {
        self.read(name, Value::as_bool)
    }
}

/// Escribe `value` en `table` o quita la clave si no hay valor.
pub fn put(table: &mut Table, name: &str, value: Option<impl Into<Value>>) {
    match value {
        Some(value) => {
            table.insert(name.into(), value.into());
        }
        None => {
            table.remove(name);
        }
    }
}

/// Cambia una sección sin perder las claves que no se conocen. Si queda vacía, se quita.
pub fn update(table: &mut Table, name: &str, change: impl FnOnce(&mut Table)) {
    let mut section = match table.remove(name) {
        Some(Value::Table(section)) => section,
        _ => Table::new(),
    };
    change(&mut section);
    if !section.is_empty() {
        table.insert(name.into(), Value::Table(section));
    }
}
